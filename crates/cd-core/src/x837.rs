//! X12 837 version 5010 claim files (dental, medical and institutional) and their validation, written as 24.3 writes
//! them: the batch text (one interchange, one functional group, one transaction set) and the "missing data" check that
//! runs before a claim may be sent electronically. Also the clinic-level override of a clearinghouse.
use crate::format::date_time;
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{NaiveDate, NaiveDateTime};
use regex::Regex;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// A fixed clock for the date and time fields (ISA09/ISA10, GS04/GS05, BHT04/BHT05); None uses the computer's clock.
static CLOCK: Mutex<Option<NaiveDateTime>> = Mutex::new(None);

/// Fixes (or with None releases) the clock the 837 header dates and times are taken from.
pub fn x837_set_clock(now: Option<NaiveDateTime>) {
    *CLOCK.lock().unwrap() = now;
}

fn clock() -> NaiveDateTime {
    CLOCK.lock().unwrap().unwrap_or_else(|| chrono::Local::now().naive_local())
}

/// The message .NET gives for a list index out of range, which 24.3 lets escape from the writer.
/// The message .NET gives for a missing record.
const NULL_REF: &str = "Object reference not set to an instance of an object.";

const INDEX_ERROR: &str = "Index was out of range. Must be non-negative and less than the size of the collection.\r\nParameter name: index";

// ---------------------------------------------------------------------------------------------------------------
// Number formatting as .NET Framework does it.

/// 15 significant digits of x (as .NET rounds a double before formatting): sign, digits, exponent of the first digit.
fn sig15(x: f64) -> (bool, Vec<u8>, i32) {
    let s = format!("{:.14e}", x.abs());
    let (m, e) = s.split_once('e').unwrap();
    let digits: Vec<u8> = m.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect();
    (x < 0.0, digits, e.parse().unwrap())
}

/// double.ToString("F<dec>"): 15 significant digits, then rounded half away from zero.
pub(crate) fn net_fixed(x: f64, dec: usize) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{:.*}", dec, 0.0);
    }
    let (neg, d, e) = sig15(x);
    // digits before the point: e+1 (may be <= 0)
    let int_len = e + 1;
    let keep = int_len + dec as i32; // digits kept
    let mut v: Vec<u8> = Vec::new();
    if keep <= 0 {
        // everything rounds away, except a first digit of 5 or more right at the rounding place
        let round_up = keep == 0 && d[0] >= 5;
        v = vec![0; dec + 1];
        if round_up {
            *v.last_mut().unwrap() = 1;
        }
    } else {
        for i in 0..keep as usize {
            v.push(if i < d.len() { d[i] } else { 0 });
        }
        if (keep as usize) < d.len() && d[keep as usize] >= 5 {
            let mut i = v.len();
            loop {
                if i == 0 {
                    v.insert(0, 1);
                    break;
                }
                i -= 1;
                if v[i] == 9 {
                    v[i] = 0;
                } else {
                    v[i] += 1;
                    break;
                }
            }
        }
        // pad leading zeros so there is at least one integer digit
        while v.len() < dec + 1 {
            v.insert(0, 0);
        }
    }
    let split = v.len() - dec;
    let mut out = String::new();
    let int: String = v[..split].iter().map(|b| (b + b'0') as char).collect();
    let int = int.trim_start_matches('0');
    out += if int.is_empty() { "0" } else { int };
    if dec > 0 {
        out.push('.');
        out.extend(v[split..].iter().map(|b| (b + b'0') as char));
    }
    let is_zero = v.iter().all(|b| *b == 0);
    if neg && !is_zero {
        out.insert(0, '-');
    }
    out
}

/// double.ToString() ("G", 15 significant digits).
pub(crate) fn net_g(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let (neg, d, e) = sig15(x);
    g_format(neg, d, e, 15)
}

/// float.ToString() ("G", 7 significant digits).
pub(crate) fn net_g_f32(x: f32) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let s = format!("{:.6e}", x.abs());
    let (m, e) = s.split_once('e').unwrap();
    let d: Vec<u8> = m.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect();
    g_format(x < 0.0, d, e.parse().unwrap(), 7)
}

fn g_format(neg: bool, mut d: Vec<u8>, e: i32, prec: i32) -> String {
    while d.len() > 1 && *d.last().unwrap() == 0 {
        d.pop();
    }
    let ds: String = d.iter().map(|b| (b + b'0') as char).collect();
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if e >= -5 && e < prec {
        if e < 0 {
            out += "0.";
            out += &"0".repeat((-e - 1) as usize);
            out += &ds;
        } else {
            let int_len = (e + 1) as usize;
            if ds.len() <= int_len {
                out += &ds;
                out += &"0".repeat(int_len - ds.len());
            } else {
                out += &ds[..int_len];
                out.push('.');
                out += &ds[int_len..];
            }
        }
    } else {
        out += &ds[..1];
        if ds.len() > 1 {
            out.push('.');
            out += &ds[1..];
        }
        out += &format!("E{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    out
}

/// (decimal)double, in units of 10^-12.
fn dec_units(x: f64) -> i128 {
    if x == 0.0 {
        return 0;
    }
    let (neg, d, e) = sig15(x);
    // value = 0.d0d1.. * 10^(e+1); units = value * 10^12
    let shift = e + 1 + 12 - d.len() as i32;
    let mut n: i128 = 0;
    for b in &d {
        n = n * 10 + *b as i128;
    }
    let n = if shift >= 0 {
        n * 10i128.pow(shift as u32)
    } else {
        let p = 10i128.pow((-shift) as u32);
        let q = n / p;
        if (n % p) * 2 >= p {
            q + 1
        } else {
            q
        }
    };
    if neg {
        -n
    } else {
        n
    }
}

/// decimal.ToString("f2") of an amount in units of 10^-12 (half away from zero).
fn dec_f2(units: i128) -> String {
    let neg = units < 0;
    let a = units.abs();
    let p = 10i128.pow(10);
    let mut cents = a / p;
    if (a % p) * 2 >= p {
        cents += 1;
    }
    format!("{}{}.{:02}", if neg && cents != 0 { "-" } else { "" }, cents / 100, cents % 100)
}

/// AmountToStrNoLeading: "F" format without leading zeros (".50").
fn amount_no_leading(x: f64) -> String {
    let r = net_fixed(x, 2);
    let b = r.as_bytes();
    let mut i = 0;
    while i < b.len() - 1 && b[i] == b'0' {
        i += 1;
    }
    r[i..].to_string()
}

fn ymd(d: NaiveDate) -> String {
    d.format("%Y%m%d").to_string()
}

fn year(d: NaiveDate) -> i32 {
    use chrono::Datelike;
    d.year()
}

// ---------------------------------------------------------------------------------------------------------------
// Regular expressions (.NET's $ also matches before a final newline, hence \n?\z).

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).unwrap())
}

macro_rules! rx {
    ($p:expr) => {{
        static R: OnceLock<Regex> = OnceLock::new();
        re(&R, $p)
    }};
}

fn zip5_only(z: &str) -> bool {
    rx!(r"^[0-9]{5}\-?\n?\z").is_match(z)
}
fn zip_ok(z: &str) -> bool {
    rx!(r"^[0-9]{5}\-?([0-9]{4})?\n?\z").is_match(z)
}
fn npi_ok(n: &str) -> bool {
    rx!(r"^(80840)?[0-9]{10}\n?\z").is_match(n)
}

/// X837_5010.HasPOBox.
pub fn has_po_box(address: &str) -> bool {
    rx!(r"(?i)\bbox(?:\b\n?\z|([\s|\-]+)?[0-9]+)|(p[\-\.\s]*o[\-\.\s]*|(post office|post)\s)b(\.|ox|in)?\b|(^p[\.]?(o|b)[\.]?\n?\z)").is_match(address)
}

/// String.ToUpper() as en-US does it (characters with no single upper-case form stay).
fn upper(s: &str) -> String {
    s.chars()
        .map(|c| {
            let mut u = c.to_uppercase();
            match (u.next(), u.next()) {
                (Some(x), None) => x,
                _ => c,
            }
        })
        .collect()
}

fn strip_invalid(s: &str) -> String {
    rx!(r#"[^\w!"&'()+,\-./;?= #]"#).replace_all(s, "").into_owned()
}

fn trunc_pad(mut s: String, max: i32, min: i32) -> String {
    if max != -1 && s.chars().count() > max as usize {
        s = s.chars().take(max as usize).collect();
    }
    if min != -1 {
        let n = s.chars().count();
        if n < min as usize {
            s += &" ".repeat(min as usize - n);
        }
    }
    s
}

/// X12Generator.Sout: no separator removal and no trimming.
fn gen_sout(input: &str, max: i32, min: i32) -> String {
    let r = strip_invalid(&upper(input)).replace('_', "");
    trunc_pad(r, max, min)
}

// ---------------------------------------------------------------------------------------------------------------
// The writer.

struct Sep {
    /// Data element separator.
    s: String,
    /// Component element separator (ISA16).
    c: String,
    /// Segment terminator with its newline.
    e: String,
}

impl Sep {
    /// X837_5010.Sout.
    fn sout(&self, input: &str, max: i32, min: i32, underscores: bool, trim: bool) -> String {
        let mut r = upper(input);
        r = r.replace(&self.s, "");
        r = r.replace(&self.c, "");
        r = r.replace(&self.e, "");
        r = strip_invalid(&r);
        if !underscores {
            r = r.replace('_', "");
        }
        if trim {
            r = r.trim().to_string();
        }
        trunc_pad(r, max, min)
    }
    fn so(&self, input: &str, max: i32) -> String {
        self.sout(input, max, -1, false, true)
    }
    fn so2(&self, input: &str, max: i32, min: i32) -> String {
        self.sout(input, max, min, false, true)
    }
}

struct Out {
    text: String,
    seg: i64,
}

impl Out {
    fn w(&mut self, t: &str) {
        self.text += t;
    }
    fn end(&mut self, sp: &Sep) {
        self.text += &sp.e;
        self.seg += 1;
    }
}

fn hex_char(hex: &str) -> Result<String> {
    match u8::from_str_radix(hex.trim(), 16) {
        Ok(b) if b < 128 => Ok((b as char).to_string()),
        Ok(_) => Ok("?".into()),
        Err(_) => fail("Could not find any recognizable digits."),
    }
}

fn is_apex(c: &Clearinghouse) -> bool {
    c.isa08 == "99999"
}
fn is_claim_connect(c: &Clearinghouse) -> bool {
    c.isa08 == "330989922"
}
fn is_colorado_medicaid(c: &Clearinghouse) -> bool {
    c.isa08 == "100000" && c.gs03 == "77016"
}
fn is_denti_cal(c: &Clearinghouse) -> bool {
    c.isa08 == "DENTICAL"
}
fn is_emdeon_dental(c: &Clearinghouse) -> bool {
    c.isa08 == "0135WCH00"
}
fn is_emdeon_medical(c: &Clearinghouse) -> bool {
    c.isa08 == "133052274"
}
fn is_ems(c: &Clearinghouse) -> bool {
    c.isa08 == "EMS"
}
fn is_etactics(c: &Clearinghouse) -> bool {
    c.isa08 == "ETACTICSINC"
}
fn is_inmediata(c: &Clearinghouse) -> bool {
    c.isa08 == "660610220"
}
fn is_lindsay(c: &Clearinghouse) -> bool {
    c.isa08 == "LTC"
}
fn is_office_ally(c: &Clearinghouse) -> bool {
    c.isa08 == "330897513"
}
fn is_eds(c: &Clearinghouse) -> bool {
    c.isa08 == "EDS"
}
fn is_passport_medicaid(c: &Clearinghouse, carrier: &Carrier) -> bool {
    c.isa08 == "61129" || carrier.elect_id == "61129"
}
fn is_tesia(c: &Clearinghouse) -> bool {
    c.isa08 == "113504607"
}
fn is_washington_medicaid(c: &Clearinghouse, carrier: &Carrier) -> bool {
    (c.isa08 == "77045" && c.isa02 == "00") || carrier.elect_id == "CKWA1" || carrier.elect_id == "77045"
}
fn is_vyne(c: &Clearinghouse) -> bool {
    c.isa08 == "RSSLL"
}

fn carrier_elect_id(carrier: &Carrier, ch: &Clearinghouse) -> String {
    let e = &carrier.elect_id;
    if e.is_empty() && is_apex(ch) {
        return "PAPRM".into();
    }
    if e.is_empty() && is_tesia(ch) {
        return "00000".into();
    }
    if e.chars().count() < 3 {
        return "06126".into();
    }
    e.clone()
}

fn gender(g: PatientGender) -> &'static str {
    match g {
        PatientGender::Male => "M",
        PatientGender::Female => "F",
        _ => "U",
    }
}

fn relat(r: Relat) -> &'static str {
    match r {
        Relat::Self_ => "18",
        Relat::Child => "19",
        Relat::Dependent => "G8",
        Relat::Employee => "20",
        Relat::HandicapDep => "G8",
        Relat::InjuredPlaintiff => "G8",
        Relat::LifePartner => "53",
        Relat::SignifOther => "G8",
        Relat::Spouse => "01",
        _ => "",
    }
}

fn student_emdeon(s: &str) -> &'static str {
    match s {
        "P" => "P",
        "F" => "F",
        _ => "N",
    }
}

fn special_program(c: EnumClaimSpecialProgram) -> &'static str {
    match c.0 {
        1 => "01",
        2 => "02",
        3 => "03",
        5 => "05",
        9 => "09",
        _ => "",
    }
}

/// X12object.GetPlaceService.
pub fn place_service_code(p: PlaceOfService) -> &'static str {
    match p.0 {
        14 => "24",
        5 => "33",
        13 => "23",
        10 => "50",
        2 => "21",
        9 => "26",
        7 => "15",
        0 | 6 => "11",
        3 => "22",
        1 => "12",
        11 => "71",
        12 => "72",
        8 => "03",
        4 => "31",
        15 => "02",
        16 => "10",
        17 => "27",
        _ => "11",
    }
}

fn area(proc: &Procedure, code: &ProcedureCode) -> &'static str {
    let ta = code.treat_area;
    if ta == TreatmentArea::Arch {
        if proc.surf == "U" {
            return "01";
        }
        if proc.surf == "L" {
            return "02";
        }
    }
    if ta == TreatmentArea::Mouth {
        return "00";
    }
    if ta == TreatmentArea::None {
        return "";
    }
    if ta == TreatmentArea::Quad {
        match proc.surf.as_str() {
            "UR" => return "10",
            "UL" => return "20",
            "LR" => return "40",
            "LL" => return "30",
            _ => {}
        }
    }
    ""
}

fn drug_unit_code(u: EnumProcDrugUnit) -> &'static str {
    match u.0 {
        2 => "GR",
        1 => "F2",
        3 => "ME",
        4 => "ML",
        5 => "UN",
        _ => "UN",
    }
}

/// Tooth.SurfTidyForClaims (US).
pub(crate) fn surf_tidy_for_claims(surf: &str, tooth: &str) -> String {
    use crate::chart_entry::{is_anterior, is_posterior};
    let l: Vec<String> = surf.chars().map(|c| upper(&c.to_string())).collect();
    let has = |x: &str| l.iter().any(|c| c == x);
    let mut out = String::new();
    if has("M") {
        out += "M";
    }
    if is_posterior(tooth) && has("O") {
        out += "O";
    }
    if is_anterior(tooth) && has("I") {
        out += "I";
    }
    if has("D") {
        out += "D";
    }
    if is_posterior(tooth) && (has("B") || has("V")) {
        out += "B";
    }
    if is_anterior(tooth) && (has("F") || has("V")) {
        out += "F";
    }
    if has("L") {
        out += "L";
    }
    out
}

fn is_super_num(t: &str) -> bool {
    let b = t.as_bytes();
    if b.len() == 1 && (b'A'..=b'T').contains(&b[0]) {
        return false;
    }
    if b.len() == 2 && (b'A'..=b'T').contains(&b[0]) && b[1] == b'S' {
        return true;
    }
    if b.is_empty() || b.len() > 2 || !(b'1'..=b'9').contains(&b[0]) || !b.iter().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let n: i64 = t.parse().unwrap_or(0);
    (51..=82).contains(&n)
}

/// int.TryParse(code) && 10000..=69990 (surgical CPT range).
fn is_surgical(code: &str) -> bool {
    matches!(code.trim().parse::<i32>(), Ok(n) if (10000..=69990).contains(&n))
}

/// Referral.GetNameFL.
pub(crate) fn referral_name_fl(r: &Referral) -> String {
    let mut s = String::new();
    if !r.f_name.is_empty() {
        s += &r.f_name;
        s += " ";
    }
    if !r.m_name.is_empty() {
        s += &r.m_name;
        s += " ";
    }
    s += &r.l_name;
    if !r.title.is_empty() {
        s += ", ";
        s += &r.title;
    }
    s
}

/// The unique diagnosis codes of the procedures (principal first) and their ICD versions.
pub(crate) fn unique_diagnoses(procs: &[Procedure], padded: bool) -> (Vec<String>, Vec<u8>) {
    let mut codes: Vec<String> = Vec::new();
    let mut vers: Vec<u8> = Vec::new();
    for p in procs {
        if p.icd_version == 9 {
            continue;
        }
        if p.is_princ_diag && !p.diagnostic_code.is_empty() {
            codes.push(p.diagnostic_code.clone());
            vers.push(p.icd_version);
            break;
        }
    }
    for p in procs {
        if p.icd_version == 9 {
            continue;
        }
        for c in [&p.diagnostic_code, &p.diagnostic_code2, &p.diagnostic_code3, &p.diagnostic_code4] {
            if !c.is_empty() && !codes.iter().zip(vers.iter()).any(|(x, v)| x == c && *v == p.icd_version) {
                codes.push(c.clone());
                vers.push(p.icd_version);
            }
        }
    }
    while padded && codes.len() < 12 {
        codes.push(String::new());
        vers.push(0);
    }
    (codes, vers)
}

/// ClaimProcs.GetForSendClaim (US): the claim's lines, without payments by total and duplicate procedures.
fn for_send_claim(list: &[ClaimProc], claim_num: i64) -> Vec<ClaimProc> {
    let mut out: Vec<ClaimProc> = Vec::new();
    for c in list {
        if c.claim_num != claim_num || c.proc_num == 0 {
            continue;
        }
        if !out.iter().any(|x| x.proc_num == c.proc_num) {
            out.push(c.clone());
        }
    }
    out
}

fn proc_from_list(list: &[Procedure], num: i64) -> Procedure {
    list.iter().find(|p| p.proc_num == num).cloned().unwrap_or_default()
}

fn ordinal(sub_num: i64, plans: &[PatPlan]) -> i64 {
    plans.iter().find(|p| p.ins_sub_num == sub_num).map_or(0, |p| p.ordinal as i64)
}

fn prov_clinic_from_list(prov: i64, clinic: i64, list: &[ProviderClinic], default: bool) -> Option<ProviderClinic> {
    let r = list.iter().find(|x| x.prov_num == prov && x.clinic_num == clinic).cloned();
    if default && r.is_none() {
        return list.iter().find(|x| x.prov_num == prov && x.clinic_num == 0).cloned();
    }
    r
}

/// What the writer and validator look up, loaded once per call (24.3 reads these from its caches).
struct Lookups {
    providers: Vec<Provider>,
    referrals: Vec<Referral>,
    elect_ids: Vec<ElectID>,
    prov_idents: Vec<ProviderIdent>,
    filing_codes: Vec<InsFilingCode>,
    sites: Vec<Site>,
    assign_ben_clinics: Vec<i64>,
    proc_codes: HashMap<i64, ProcedureCode>,
    specialties: Vec<Def>,
    prefs: HashMap<String, String>,
    clinics_on: bool,
}

impl Lookups {
    fn pref(&self, name: &str) -> String {
        self.prefs.get(name).cloned().unwrap_or_default()
    }
    fn pref_bool(&self, name: &str) -> bool {
        self.pref(name) == "1"
    }
    fn prov(&self, num: i64) -> Provider {
        self.providers.iter().find(|p| p.prov_num == num).cloned().unwrap_or_default()
    }
    fn referral(&self, num: i64) -> Option<Referral> {
        if num == 0 {
            return None;
        }
        self.referrals.iter().find(|r| r.referral_num == num).cloned()
    }
    fn elect_id(&self, payor: &str) -> Option<&ElectID> {
        self.elect_ids.iter().find(|e| e.payor_id == payor)
    }
    fn idents(&self, prov: i64, payor: &str) -> Vec<ProviderIdent> {
        self.prov_idents.iter().filter(|x| x.prov_num == prov && x.payor_id == payor).cloned().collect()
    }
    /// X12Generator.GetTaxonomy.
    fn taxonomy(&self, p: &Provider) -> String {
        if !p.taxonomy_code_override.is_empty() {
            return p.taxonomy_code_override.clone();
        }
        let Some(def) = self.specialties.iter().find(|d| d.def_num == p.specialty) else { return "1223G0001X".into() };
        match def.item_name.as_str() {
            "General" => "1223G0001X",
            "Hygienist" => "124Q00000X",
            "PublicHealth" => "1223D0001X",
            "Endodontics" => "1223E0200X",
            "Pathology" => "1223P0106X",
            "Radiology" => "1223X0008X",
            "Surgery" => "1223S0112X",
            "Ortho" => "1223X0400X",
            "Pediatric" => "1223P0221X",
            "Perio" => "1223P0300X",
            "Prosth" => "1223P0700X",
            "Denturist" => "122400000X",
            "Assistant" => "126800000X",
            "LabTech" => "126900000X",
            _ => "1223G0001X",
        }
        .into()
    }
    fn filing_code(&self, sp: &Sep, plan: &InsPlan) -> String {
        let code = self.filing_codes.iter().find(|f| f.ins_filing_code_num == plan.filing_code).map_or("CI".to_string(), |f| f.eclaim_code.clone());
        if code.is_empty() || code.chars().count() > 2 {
            return "CI".into();
        }
        sp.so2(&code, 2, 1)
    }
    fn assignment_of_benefits(&self, claim: &Claim, sub: &InsSub) -> bool {
        if self.assign_ben_clinics.contains(&claim.clinic_num) {
            return false;
        }
        sub.assign_ben
    }
    fn subscriber_id(&self, plans: &[PatPlan], sub: &InsSub) -> String {
        if !self.pref_bool("EclaimsSubscIDUsesPatID") {
            return sub.subscriber_id.clone();
        }
        if let Some(pp) = plans.iter().find(|p| p.ins_sub_num == sub.ins_sub_num) {
            if !pp.pat_id.trim().is_empty() {
                return pp.pat_id.clone();
            }
        }
        sub.subscriber_id.clone()
    }
    fn is_medicaid(&self, carrier: &Carrier) -> bool {
        self.elect_id(&carrier.elect_id).is_some_and(|e| e.is_medicaid)
    }
    /// GetOrderingProviderForProc.
    fn ordering_prov(&self, claim: &Claim, carrier: &Carrier, proc: &Procedure, treat: &Provider) -> Option<Provider> {
        let from_referral = |num: i64| -> Option<Provider> {
            self.referral(num).map(|r| Provider {
                is_not_person: r.not_person,
                abbr: format!("Referral: {}", referral_name_fl(&r)),
                f_name: r.f_name.clone(),
                mi: r.m_name.clone(),
                l_name: r.l_name.clone(),
                national_prov_id: r.national_prov_id.clone(),
                ..Default::default()
            })
        };
        if proc.prov_order_override != 0 {
            return Some(self.prov(proc.prov_order_override));
        }
        if proc.ordering_referral_num != 0 {
            return from_referral(proc.ordering_referral_num);
        }
        if claim.prov_order_override != 0 {
            return Some(self.prov(claim.prov_order_override));
        }
        if claim.ordering_referral_num != 0 {
            return from_referral(claim.ordering_referral_num);
        }
        if self.pref_bool("ClaimMedProvTreatmentAsOrdering") {
            return Some(treat.clone());
        }
        if self.is_medicaid(carrier) {
            return Some(treat.clone());
        }
        None
    }
}

const PREF_NAMES: &[&str] = &[
    "UseBillingAddressOnClaims",
    "PracticeBillingAddress",
    "PracticeBillingAddress2",
    "PracticeBillingCity",
    "PracticeBillingST",
    "PracticeBillingZip",
    "PracticeBillingPhone",
    "PracticeAddress",
    "PracticeAddress2",
    "PracticeCity",
    "PracticeST",
    "PracticeZip",
    "PracticePhone",
    "PracticeTitle",
    "PracticePayToAddress",
    "PracticePayToAddress2",
    "PracticePayToCity",
    "PracticePayToST",
    "PracticePayToZip",
    "ClaimCobInsPaidBehavior",
    "EclaimsSeparateTreatProv",
    "EclaimsSubscIDUsesPatID",
    "ClaimMedProvTreatmentAsOrdering",
    "EasyNoClinics",
    "EasyHideDentalSchools",
];

impl Session {
    fn x837_lookups(&mut self) -> Result<Lookups> {
        let mut prefs = HashMap::new();
        for n in PREF_NAMES {
            prefs.insert(n.to_string(), self.db.pref(n)?.unwrap_or_default());
        }
        let order = if prefs.get("EasyHideDentalSchools").map(|s| s.as_str()) == Some("1") { "ORDER BY ItemOrder" } else { "" };
        let providers = self.db.select::<Provider>(order, ())?;
        let clinics_on = prefs.get("EasyNoClinics").map(|s| s.as_str()) == Some("0");
        Ok(Lookups {
            providers,
            referrals: self.db.select::<Referral>("ORDER BY LName", ())?,
            elect_ids: self.db.select::<ElectID>("ORDER BY CarrierName", ())?,
            prov_idents: self.db.select::<ProviderIdent>("", ())?,
            filing_codes: self.db.select::<InsFilingCode>("ORDER BY ItemOrder", ())?,
            sites: self.db.select::<Site>("ORDER BY Description", ())?,
            assign_ben_clinics: self
                .db
                .select::<ClinicPref>("WHERE PrefName = 'InsDefaultAssignBen'", ())?
                .into_iter()
                .map(|c| c.clinic_num)
                .collect(),
            proc_codes: HashMap::new(),
            specialties: self.db.select::<Def>("WHERE Category = ?", (DefCat::ProviderSpecialties.0,))?,
            prefs,
            clinics_on,
        })
    }

    fn x837_proc_code(&mut self, lk: &mut Lookups, code_num: i64) -> Result<ProcedureCode> {
        if let Some(c) = lk.proc_codes.get(&code_num) {
            return Ok(c.clone());
        }
        let c = self.db.select_one::<ProcedureCode>(code_num)?.unwrap_or_default();
        lk.proc_codes.insert(code_num, c.clone());
        Ok(c)
    }

    /// Clearinghouses.OverrideFields(hq, clinicNum): the HQ clearinghouse with the clinic's own non-blank fields.
    pub fn clearinghouse_override(&mut self, hq: &Clearinghouse, clinic_num: i64) -> Result<Clearinghouse> {
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() == Some("0");
        let clinic_num = if clinics_on { clinic_num } else { 0 };
        let mut r = hq.clone();
        if clinic_num == 0 {
            return Ok(r);
        }
        let found = self.db.select::<Clearinghouse>("WHERE HqClearinghouseNum = ? AND ClinicNum = ?", (hq.clearinghouse_num, clinic_num))?;
        let Some(c) = found.into_iter().next() else { return Ok(r) };
        r.hq_clearinghouse_num = c.hq_clearinghouse_num;
        r.clearinghouse_num = c.clearinghouse_num;
        r.clinic_num = c.clinic_num;
        r.is_era_download_allowed = c.is_era_download_allowed;
        r.is_claim_export_allowed = c.is_claim_export_allowed;
        if !c.export_path.is_empty() {
            r.export_path = c.export_path;
        }
        if !c.sender_tin.is_empty() {
            r.sender_tin = c.sender_tin;
        }
        if !c.password.is_empty() {
            r.password = c.password;
        }
        if !c.response_path.is_empty() {
            r.response_path = c.response_path;
        }
        if !c.client_program.is_empty() {
            r.client_program = c.client_program;
        }
        if !c.login_id.is_empty() {
            r.login_id = c.login_id;
        }
        if !c.sender_name.is_empty() {
            r.sender_name = c.sender_name;
        }
        if !c.sender_telephone.is_empty() {
            r.sender_telephone = c.sender_telephone;
        }
        if !c.location_id.is_empty() {
            r.location_id = c.location_id;
        }
        r.is_attachment_send_allowed = c.is_attachment_send_allowed;
        Ok(r)
    }

    /// x837Controller.GenerateBatch for the 5010 formats: the batch text for the claims, in the order given, all for
    /// one clearinghouse (clinic level), one clinic and one kind of claim. A claim whose fee differs from the sum of
    /// its lines has its fee corrected, as 24.3 does.
    pub fn x837_generate(&mut self, ch: &Clearinghouse, batch_num: i32, claim_nums: &[i64], med_type: EnumClaimMedType) -> Result<String> {
        if ch.eformat == ElectronicClaimFormat::x837D_4010 {
            return fail("The 4010 claim format is not built yet in this program. Use the original program for this clearinghouse.");
        }
        if ch.sender_tin.is_empty() {
            // 24.3 sends its own company's submitter ID, name and phone here; this program has none of its own.
            return fail("Enter the sender TIN, name and telephone for this clearinghouse in its setup before sending claims.");
        }
        let sp = Sep {
            s: if ch.separator_data.is_empty() { "*".into() } else { hex_char(&ch.separator_data)? },
            c: if ch.isa16.is_empty() { ":".into() } else { hex_char(&ch.isa16)? },
            e: if ch.separator_segment.is_empty() { "~\r\n".into() } else { hex_char(&ch.separator_segment)? + "\r\n" },
        };
        let mut o = Out { text: String::new(), seg: 0 };
        let now = clock();
        let s = sp.s.clone();
        let batch9 = format!("{batch_num:09}");
        o.w(&format!(
            "ISA{s}00{s}{}{s}00{s}{}{s}{}{s}{}{s}{}{s}{}{s}{}{s}{}{s}^{s}00501{s}{batch9}{s}0{s}{}{s}{}{}",
            sp.so2(&ch.isa02, 10, 10),
            sp.so2(&ch.isa04, 10, 10),
            ch.isa05,
            gen_sout(&ch.sender_tin, 15, 15),
            ch.isa07,
            sp.sout(&ch.isa08, 15, 15, true, true),
            now.format("%y%m%d"),
            now.format("%H%M"),
            ch.isa15,
            sp.c,
            sp.e
        ));
        self.x837_group(&mut o, &sp, ch, batch_num, claim_nums, med_type, now)?;
        o.w(&format!("IEA{s}1{s}{batch9}{}", sp.e));
        // Written as UTF-8 and read back as ASCII: every byte of a non-ASCII character becomes '?'.
        Ok(o.text.chars().map(|c| if c.is_ascii() { c.to_string() } else { "?".repeat(c.len_utf8()) }).collect())
    }

    #[allow(clippy::too_many_arguments)]
    fn x837_group(&mut self, o: &mut Out, sp: &Sep, ch: &Clearinghouse, batch_num: i32, claim_nums: &[i64], med_type: EnumClaimMedType, now: NaiveDateTime) -> Result<()> {
        let s = sp.s.as_str();
        let c = sp.c.as_str();
        let medical = med_type == EnumClaimMedType::Medical;
        let inst = med_type == EnumClaimMedType::Institutional;
        let dental = med_type == EnumClaimMedType::Dental;
        let mut lk = self.x837_lookups()?;
        let transaction_num = 1;
        let group_control = batch_num.to_string();
        let industry = if medical {
            "005010X222A1"
        } else if inst {
            "005010X223A2"
        } else if dental {
            "005010X224A2"
        } else {
            ""
        };
        o.w(&format!(
            "GS{s}HC{s}{}{s}{}{s}{}{s}{}{s}{group_control}{s}X{s}{industry}{}",
            gen_sout(&ch.sender_tin, 15, 2),
            sp.sout(&ch.gs03, 15, 2, true, true),
            now.format("%Y%m%d"),
            now.format("%H%M"),
            sp.e
        ));
        o.seg = 0;
        o.w(&format!("ST{s}837{s}{transaction_num:04}{s}{industry}"));
        o.end(sp);
        o.w(&format!("BHT{s}0019{s}00{s}{transaction_num:04}{s}{}{s}{}{s}CH", now.format("%Y%m%d"), now.format("%H%M%S")));
        o.end(sp);
        // 1000A submitter (SenderTIN is required above).
        o.w(&format!("NM1{s}41{s}2{s}{}{s}{s}{s}{s}{s}46{s}{}", sp.so(&ch.sender_name, 60), sp.so2(&ch.sender_tin, 80, 2)));
        o.end(sp);
        o.w(&format!("PER{s}IC{s}"));
        if is_claim_connect(ch) || is_emdeon_medical(ch) {
            o.w(&format!("{}{s}", sp.so(&ch.sender_name, 60)));
        } else {
            o.w(s);
        }
        o.w(&format!("TE{s}{}", ch.sender_telephone));
        o.end(sp);
        // 1000B receiver
        o.w(&format!("NM1{s}40{s}2{s}"));
        if is_claim_connect(ch) {
            o.w(&format!("CLAIMCONNECT{s}"));
        } else if is_denti_cal(ch) {
            o.w(&format!("DENTICAL{s}"));
        } else if is_etactics(ch) {
            o.w(&format!("ETACTICSINC{s}"));
        } else {
            o.w(&format!("{}{s}", sp.so(&ch.description, 60)));
        }
        o.w(&format!("{s}{s}{s}{s}46{s}"));
        if is_denti_cal(ch) {
            o.w("1822287119");
        } else if is_etactics(ch) {
            o.w("ETACTICSINC");
        } else {
            o.w(&sp.sout(&ch.isa08, 80, 2, true, true));
        }
        o.end(sp);
        let mut hl_count = 1;
        let mut claims_all: Vec<Claim> = Vec::new();
        for n in claim_nums {
            if let Some(cl) = self.db.select_one::<Claim>(*n)? {
                claims_all.push(cl);
            }
        }
        let mut prov_nums: Vec<i64> = Vec::new();
        for cl in &claims_all {
            if !prov_nums.contains(&cl.prov_bill) {
                prov_nums.push(cl.prov_bill);
            }
        }
        for cl in &claims_all {
            if !prov_nums.contains(&cl.prov_treat) {
                prov_nums.push(cl.prov_treat);
            }
        }
        let list_prov_clinics: Vec<ProviderClinic> = if prov_nums.is_empty() {
            Vec::new()
        } else {
            let list = prov_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", ");
            self.db.select::<ProviderClinic>(&format!("WHERE ProvNum IN({list})"), ())?
        };
        let mut site: Option<Site> = None;
        let mut clinic: Option<Clinic> = None;
        let mut other_sub = InsSub::default();
        let mut other_subsc = Patient::default();
        let mut other_carrier = Carrier::default();
        for &claim_num in claim_nums {
            // ---- initialize
            let Some(mut claim) = self.db.select_one::<Claim>(claim_num)? else { return fail(NULL_REF) };
            let Some(ins_plan) = self.db.select_one::<InsPlan>(claim.plan_num)? else { return fail(NULL_REF) };
            let sub = if claim.ins_sub_num == 0 { InsSub::default() } else { self.db.select_one::<InsSub>(claim.ins_sub_num)?.unwrap_or_default() };
            let mut other_plan: Option<InsPlan> = None;
            if claim.plan_num2 > 0 {
                let Some(op) = self.db.select_one::<InsPlan>(claim.plan_num2)? else { return fail(NULL_REF) };
                other_sub = if claim.ins_sub_num2 == 0 { InsSub::default() } else { self.db.select_one::<InsSub>(claim.ins_sub_num2)?.unwrap_or_default() };
                let Some(os) = self.db.select_one::<Patient>(other_sub.subscriber)? else { return fail(NULL_REF) };
                other_subsc = os;
                other_carrier = self.db.select_one::<Carrier>(op.carrier_num)?.unwrap_or_default();
                other_plan = Some(op);
            }
            let Some(patient) = self.db.select_one::<Patient>(claim.pat_num)? else { return fail(NULL_REF) };
            let Some(subscriber) = self.db.select_one::<Patient>(sub.subscriber)? else { return fail(NULL_REF) };
            let carrier = self.db.select_one::<Carrier>(ins_plan.carrier_num)?.unwrap_or_default();
            let claim_proc_list = self.db.select::<ClaimProc>("WHERE PatNum = ? ORDER BY LineNumber", (patient.pat_num,))?;
            let claim_procs = for_send_claim(&claim_proc_list, claim.claim_num);
            let proc_list = self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus != 6 ORDER BY ProcDate", (claim.pat_num,))?;
            if claim_procs.iter().any(|cp| !proc_list.iter().any(|p| p.proc_num == cp.proc_num)) {
                return fail(format!(
                    "The following claim is linked to an invalid estimate:\r\nPatNum: {}\r\nDate: {}\r\nDelete the claim, run Database Maintenance, and recreate the claim.",
                    claim.pat_num,
                    date_time(claim.date_service.and_hms_opt(0, 0, 0).unwrap())
                ));
            }
            let initial_list = self.db.select::<ToothInitial>("WHERE PatNum = ?", (claim.pat_num,))?;
            let pat_plans = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (patient.pat_num,))?;
            if let Some(first) = proc_list.iter().find(|p| claim_procs.iter().any(|y| y.proc_num == p.proc_num) && p.site_num != 0) {
                site = lk.sites.iter().find(|x| x.site_num == first.site_num).cloned();
            }
            // ---- billing provider
            if lk.clinics_on {
                clinic = if claim.clinic_num == 0 { None } else { self.db.select_one::<Clinic>(claim.clinic_num)? };
            }
            let clinic_num = clinic.as_ref().map_or(0, |x| x.clinic_num);
            let prov_clinic_bill = prov_clinic_from_list(claim.prov_bill, clinic_num, &list_prov_clinics, true);
            o.w(&format!("HL{s}{hl_count}{s}{s}20{s}1"));
            o.end(sp);
            let Some(mut bill_prov) = lk.providers.iter().find(|p| p.prov_num == claim.prov_bill).cloned() else { return fail(NULL_REF) };
            let use_prv_billing =
                claim.prov_bill == claim.prov_treat || medical || inst || is_passport_medicaid(ch, &carrier) || is_washington_medicaid(ch, &carrier);
            if use_prv_billing {
                o.w(&format!("PRV{s}BI{s}PXC{s}{}", lk.taxonomy(&bill_prov)));
                o.end(sp);
            }
            if inst {
                bill_prov.is_not_person = true;
            }
            nm1_provider(o, sp, "85", &bill_prov.f_name, &bill_prov.mi, &bill_prov.l_name, &bill_prov.national_prov_id, bill_prov.is_not_person);
            let (ba1, ba2, bcity, bstate, bzip) = if let Some(cl) = clinic.as_ref().filter(|x| x.use_bill_addr_on_claims) {
                (cl.billing_address.clone(), cl.billing_address2.clone(), cl.billing_city.clone(), cl.billing_state.clone(), cl.billing_zip.clone())
            } else if lk.pref_bool("UseBillingAddressOnClaims") {
                (
                    lk.pref("PracticeBillingAddress"),
                    lk.pref("PracticeBillingAddress2"),
                    lk.pref("PracticeBillingCity"),
                    lk.pref("PracticeBillingST"),
                    lk.pref("PracticeBillingZip"),
                )
            } else if let Some(cl) = clinic.as_ref() {
                (cl.address.clone(), cl.address2.clone(), cl.city.clone(), cl.state.clone(), cl.zip.clone())
            } else {
                (lk.pref("PracticeAddress"), lk.pref("PracticeAddress2"), lk.pref("PracticeCity"), lk.pref("PracticeST"), lk.pref("PracticeZip"))
            };
            write_address(o, sp, &ba1, &ba2, &bcity, &bstate, &bzip, 2);
            o.w(&format!("REF{s}"));
            if medical || dental {
                o.w(&format!("{}{s}", if bill_prov.using_tin { "EI" } else { "SY" }));
            } else if inst {
                o.w(&format!("EI{s}"));
            }
            o.w(&sp.so(&bill_prov.ssn, 50));
            o.end(sp);
            if dental {
                if !is_denti_cal(ch) {
                    if let Some(pc) = prov_clinic_bill.as_ref().filter(|x| !x.state_license.is_empty()) {
                        o.w(&format!("REF{s}0B{s}{}", sp.so(&pc.state_license, 50)));
                        o.end(sp);
                    }
                }
                if is_emdeon_dental(ch) {
                    for id in lk.idents(bill_prov.prov_num, &carrier.elect_id) {
                        if id.supp_id_type == ProviderSupplementalID::SiteNumber {
                            o.w(&format!("REF{s}G5{s}{}", sp.so(&id.id_number, 50)));
                            o.end(sp);
                        }
                    }
                }
            }
            o.w(&format!("PER{s}IC{s}{}{s}TE{s}", sp.so(&lk.pref("PracticeTitle"), 60)));
            if lk.pref_bool("UseBillingAddressOnClaims") {
                o.w(&sp.so(&lk.pref("PracticeBillingPhone"), 256));
            } else if let Some(cl) = clinic.as_ref() {
                o.w(&sp.so(&cl.phone, 256));
            } else {
                o.w(&sp.so(&lk.pref("PracticePhone"), 256));
            }
            o.end(sp);
            let nm102 = |bill_prov: &Provider| if inst { "2" } else if bill_prov.is_not_person { "2" } else { "1" };
            if let Some(cl) = clinic.as_ref().filter(|x| !x.pay_to_address.is_empty()) {
                o.w(&format!("NM1{s}87{s}{}", nm102(&bill_prov)));
                o.end(sp);
                // 24.3 passes 55 as a format argument here, so this line is not shortened.
                o.w(&format!("N3{s}{}", sp.so(&cl.pay_to_address, -1)));
                if !cl.pay_to_address2.is_empty() {
                    o.w(&format!("{s}{}", sp.so(&cl.pay_to_address2, 55)));
                }
                o.end(sp);
                o.w(&format!(
                    "N4{s}{}{s}{}{s}{}",
                    sp.so(&cl.pay_to_city, 30),
                    sp.so2(&cl.pay_to_state, 2, 2),
                    sp.so(&cl.pay_to_zip.replace('-', ""), 15)
                ));
                o.end(sp);
            } else if !lk.pref("PracticePayToAddress").is_empty() {
                o.w(&format!("NM1{s}87{s}{}", nm102(&bill_prov)));
                o.end(sp);
                write_address(
                    o,
                    sp,
                    &lk.pref("PracticePayToAddress"),
                    &lk.pref("PracticePayToAddress2"),
                    &lk.pref("PracticePayToCity"),
                    &lk.pref("PracticePayToST"),
                    &lk.pref("PracticePayToZip"),
                    2,
                );
            }
            let parent_prov = hl_count;
            hl_count += 1;
            // ---- subscriber
            let has_subord = if claim.pat_relat == Relat::Self_ { "0" } else { "1" };
            o.w(&format!("HL{s}{hl_count}{s}{parent_prov}{s}22{s}{has_subord}"));
            o.end(sp);
            o.w(&format!("SBR{s}"));
            let mut claim_is_primary = true;
            if claim.claim_type == "PreAuth" {
                if other_plan.is_some() && ordinal(claim.ins_sub_num2, &pat_plans) < ordinal(claim.ins_sub_num, &pat_plans) {
                    claim_is_primary = false;
                }
            } else if other_plan.as_ref().is_some_and(|op| op.is_medical || ins_plan.is_medical) {
                if ordinal(claim.ins_sub_num2, &pat_plans) < ordinal(claim.ins_sub_num, &pat_plans) {
                    claim_is_primary = false;
                }
            } else if claim.claim_type == "P" {
            } else if claim.claim_type == "S" {
                claim_is_primary = false;
            }
            o.w(&format!("{}{s}", if claim_is_primary { "P" } else { "S" }));
            let relationship_code = if claim.pat_relat == Relat::Self_ { "18" } else { "" };
            o.w(&format!("{relationship_code}{s}{}{s}", sp.so(&ins_plan.group_num, 50)));
            if !ins_plan.group_num.is_empty() {
                o.w(s);
            } else {
                o.w(&format!("{}{s}", sp.so(&ins_plan.group_name, 60)));
            }
            o.w(&format!("{s}{s}{s}{s}{}", lk.filing_code(sp, &ins_plan)));
            o.end(sp);
            let subs_id = lk.subscriber_id(&pat_plans, &sub);
            o.w(&format!(
                "NM1{s}IL{s}1{s}{}{s}{}{s}{}{s}{s}{s}MI{s}{}",
                sp.so(&subscriber.l_name, 60),
                sp.so(&subscriber.f_name, 35),
                sp.so(&subscriber.middle_i, 25),
                sp.so2(&subs_id.replace('-', ""), 80, 2)
            ));
            o.end(sp);
            let subsc_include = if is_apex(ch)
                || is_claim_connect(ch)
                || is_emdeon_dental(ch)
                || is_emdeon_medical(ch)
                || is_lindsay(ch)
                || is_office_ally(ch)
                || is_eds(ch)
                || is_vyne(ch)
            {
                true
            } else {
                claim.pat_relat == Relat::Self_
            };
            if subsc_include {
                write_address(o, sp, &subscriber.address, &subscriber.address2, &subscriber.city, &subscriber.state, &subscriber.zip, 2);
                o.w(&format!("DMG{s}D8{s}{}{s}{}", ymd(subscriber.birthdate), gender(subscriber.gender)));
                o.end(sp);
            }
            o.w(&format!("NM1{s}PR{s}2{s}"));
            if is_ems(ch) {
                let emp = self.x837_employer(ins_plan.employer_num)?;
                o.w(&format!("{}|{}{s}", sp.so(&carrier.carrier_name, 30), sp.so(&emp, 30)));
            } else if is_denti_cal(ch) {
                o.w(&format!("DENTICAL{s}"));
            } else {
                o.w(&format!("{}{s}", sp.so(&carrier.carrier_name, 60)));
            }
            o.w(&format!("{s}{s}{s}{s}PI{s}"));
            o.w(&sp.so2(&carrier_elect_id(&carrier, ch), 80, 2));
            o.end(sp);
            write_address(o, sp, &carrier.address, &carrier.address2, &carrier.city, &carrier.state, &carrier.zip, -1);
            if !is_denti_cal(ch) {
                write_ref_g2_lu(o, sp, &lk, &bill_prov, &carrier.elect_id);
            }
            let parent_subsc = hl_count;
            hl_count += 1;
            // ---- patient
            if claim.pat_relat != Relat::Self_ {
                o.w(&format!("HL{s}{hl_count}{s}{parent_subsc}{s}23{s}0"));
                o.end(sp);
                if is_emdeon_dental(ch) {
                    o.w(&format!("PAT{s}{}{s}{s}{s}{}", relat(claim.pat_relat), student_emdeon(&patient.student_status)));
                } else {
                    o.w(&format!("PAT{s}{}", relat(claim.pat_relat)));
                }
                o.end(sp);
                o.w(&format!("NM1{s}QC{s}1{s}{}{s}{}", sp.so(&patient.l_name, 60), sp.so(&patient.f_name, 35)));
                if !patient.middle_i.is_empty() {
                    o.w(&format!("{s}{}", sp.so(&patient.middle_i, 25)));
                }
                o.end(sp);
                write_address(o, sp, &patient.address, &patient.address2, &patient.city, &patient.state, &patient.zip, 2);
                o.w(&format!("DMG{s}D8{s}{}{s}{}", ymd(patient.birthdate), gender(patient.gender)));
                o.end(sp);
                hl_count += 1;
            }
            // ---- CLM
            let mut clm01 = claim.claim_identifier.clone();
            if is_denti_cal(ch) {
                clm01 = sp.so(&clm01, 17);
            } else if is_emdeon_medical(ch) {
                clm01 = clm01.replace('/', "-");
            }
            let freq = match claim.correction_type.0 {
                1 => "7",
                2 => "8",
                _ => "1",
            };
            let fee_units: i128 = claim_procs.iter().map(|x| dec_units(x.fee_billed)).sum();
            if fee_units != dec_units(claim.claim_fee) {
                let old = claim.clone();
                claim.claim_fee = (fee_units as f64) / 1e12;
                self.db.update(&claim, &old)?;
            }
            let fee_f2 = dec_f2(fee_units);
            o.w(&format!("CLM{s}{}{s}{fee_f2}{s}{s}{s}", sp.so(&clm01, 20)));
            if inst {
                let ub = &claim.uniform_bill_type;
                if ub.chars().count() < 3 {
                    return fail("Index and length must refer to a location within the string.\r\nParameter name: length");
                }
                let u: Vec<char> = ub.chars().collect();
                o.w(&format!("{}{}{c}A{c}{}{s}", u[0], u[1], u[2]));
            } else {
                o.w(&format!("{}{c}B{c}{freq}{s}", place_service_code(claim.place_service)));
            }
            if medical || dental {
                o.w(&format!("Y{s}"));
            } else if inst {
                o.w(s);
            }
            o.w(&format!(
                "A{s}{}{s}{}",
                if lk.assignment_of_benefits(&claim, &sub) { "Y" } else { "N" },
                if sub.release_info { "Y" } else { "I" }
            ));
            if medical || dental {
                let special = claim.special_program_code != EnumClaimSpecialProgram::none;
                let preauth = claim.claim_type == "PreAuth";
                if year(claim.accident_date) > 1880 || special || preauth {
                    o.w(&format!("{s}{s}{}", related_causes(sp, &claim)));
                }
                if special || preauth {
                    o.w(&format!("{s}{}", special_program(claim.special_program_code)));
                }
                if preauth {
                    o.w(&format!("{s}{s}{s}{s}{s}{s}{s}PB"));
                }
            }
            o.end(sp);
            // ---- DTP
            if medical {
                dtp_onset(o, sp, &claim, "431");
                dtp_other(o, sp, &claim, "454");
                dtp_other(o, sp, &claim, "304");
                dtp_other(o, sp, &claim, "453");
                if year(claim.accident_date) > 1880 {
                    o.w(&format!("DTP{s}439{s}D8{s}{}", ymd(claim.accident_date)));
                    o.end(sp);
                } else {
                    dtp_other(o, sp, &claim, "439");
                }
                dtp_onset(o, sp, &claim, "484");
                dtp_other(o, sp, &claim, "455");
                dtp_other(o, sp, &claim, "471");
                dtp_other(o, sp, &claim, "090");
                dtp_other(o, sp, &claim, "091");
                dtp_other(o, sp, &claim, "444");
            } else if inst {
                if year(claim.date_service) > 1880 {
                    o.w(&format!("DTP{s}434{s}RD8{s}{}-{}", ymd(claim.date_service), ymd(claim.date_service)));
                    o.end(sp);
                }
            } else if dental {
                if year(claim.accident_date) > 1880 {
                    o.w(&format!("DTP{s}439{s}D8{s}{}", ymd(claim.accident_date)));
                    o.end(sp);
                }
                if year(claim.ortho_date) > 1880 {
                    o.w(&format!("DTP{s}452{s}D8{s}{}", ymd(claim.ortho_date)));
                    o.end(sp);
                }
                if claim.claim_type != "PreAuth" && year(claim.date_service) > 1880 {
                    o.w(&format!("DTP{s}472{s}D8{s}{}", ymd(claim.date_service)));
                    o.end(sp);
                }
            }
            // ---- DN1 DN2 CL1
            if dental {
                if claim.is_ortho {
                    let total = if claim.ortho_total_m > 0 { claim.ortho_total_m.to_string() } else { String::new() };
                    o.w(&format!("DN1{s}{total}{s}{}", claim.ortho_remain_m));
                    o.end(sp);
                }
                let mut missing: Vec<String> = Vec::new();
                for ti in &initial_list {
                    if (ti.initial_type == ToothInitialType::Missing || ti.initial_type == ToothInitialType::Hidden)
                        && crate::chart_entry::is_valid_tooth(&ti.tooth_num)
                        && !is_super_num(&ti.tooth_num)
                        && !missing.contains(&ti.tooth_num)
                    {
                        missing.push(ti.tooth_num.clone());
                    }
                }
                let mut count_missing = 0;
                for t in &missing {
                    let mut skip = false;
                    for cp in &claim_procs {
                        let p = proc_from_list(&proc_list, cp.proc_num);
                        let pc = self.x837_proc_code(&mut lk, p.code_num)?;
                        if pc.paint_type == ToothPaintingType::Extraction && &p.tooth_num == t {
                            skip = true;
                            break;
                        }
                    }
                    if skip {
                        continue;
                    }
                    count_missing += 1;
                    if count_missing > 35 {
                        continue;
                    }
                    o.w(&format!("DN2{s}{t}{s}M{s}{s}{s}{s}JP"));
                    o.end(sp);
                }
            }
            if inst {
                o.w(&format!("CL1{s}{}{s}{}{s}{}", claim.admission_type_code, claim.admission_source_code, claim.patient_status_code));
                o.end(sp);
            }
            // ---- PWK
            let mut pwk01 = "  ";
            if claim.attached_flags.contains("EoB") {
                pwk01 = "EB";
            }
            if claim.attached_flags.contains("Perio") {
                pwk01 = if dental { "P6" } else { "OZ" };
            }
            if claim.attached_flags.contains("Misc") || claim.attached_flags.contains("Note") || claim.attached_images > 0 {
                pwk01 = "OZ";
            }
            if claim.radiographs > 0 {
                pwk01 = "RB";
            }
            if claim.attached_models > 0 {
                pwk01 = "DA";
            }
            if !claim.attachment_id.is_empty() && pwk01.trim().is_empty() {
                pwk01 = "OZ";
            }
            let pwk02 = if is_denti_cal(ch) {
                "FT"
            } else if claim.attached_flags.contains("Mail") {
                "BM"
            } else {
                "EL"
            };
            let mut pwk06 = claim.attachment_id.clone();
            if pwk02 == "BM" && pwk06.is_empty() {
                pwk06 = "00".into();
            }
            let pwk06 = sp.so2(&pwk06, 80, 2);
            if !pwk01.trim().is_empty() && !pwk06.is_empty() {
                o.w(&format!("PWK{s}{pwk01}{s}{pwk02}{s}{s}{s}AC{s}{pwk06}"));
                o.end(sp);
            }
            // ---- AMT
            if (medical || dental) && claim.share_of_cost > 0.0 {
                o.w(&format!("AMT{s}F5{s}{}", net_fixed(claim.share_of_cost, 2)));
                o.end(sp);
            }
            // ---- REF
            if dental && !claim.pre_auth_string.is_empty() {
                o.w(&format!("REF{s}G3{s}{}", sp.so(&claim.pre_auth_string, 50)));
                o.end(sp);
            }
            let ub: Vec<char> = claim.uniform_bill_type.chars().collect();
            if claim.correction_type != ClaimCorrectionType::Original || (ub.len() > 2 && matches!(ub[2], '6' | '7' | '8')) {
                o.w(&format!("REF{s}F8{s}{}", sp.so(&claim.orig_ref_num, 50)));
                o.end(sp);
            }
            if !claim.ref_num_string.is_empty() {
                o.w(&format!("REF{s}9F{s}{}", sp.so(&claim.ref_num_string, 30)));
                o.end(sp);
            }
            if !claim.prior_authorization_number.is_empty() {
                o.w(&format!("REF{s}G1{s}{}", sp.so(&claim.prior_authorization_number, 50)));
                o.end(sp);
            }
            if is_claim_connect(ch) {
                o.w(&format!("REF{s}D9{s}{}", sp.so(&claim.claim_identifier, 20)));
                o.end(sp);
            }
            // ---- NTE
            let mut note = String::new();
            if !claim.attachment_id.is_empty() && !claim.claim_note.starts_with(&claim.attachment_id) && !is_denti_cal(ch) && !is_claim_connect(ch) {
                note = format!("{} ", claim.attachment_id);
            }
            note += &claim.claim_note;
            let max_note = if medical {
                80
            } else if inst {
                800
            } else if dental {
                400
            } else {
                0
            };
            let note_u16: Vec<u16> = note.encode_utf16().collect();
            let mut j = 0;
            while j < max_note.min(note_u16.len()) {
                let rest = String::from_utf16_lossy(&note_u16[j..]);
                o.w(&format!("NTE{s}ADD{s}{}", sp.sout(&rest, 80, -1, false, false)));
                o.end(sp);
                j += 80;
            }
            // ---- HI
            let diag_procs = self.x837_procs_of(&claim_procs)?;
            let (diags, diag_vers) = unique_diagnoses(&diag_procs, false);
            let has_first = !diags.is_empty() && !diags[0].is_empty();
            let q = |v: u8, a: &'static str, b: &'static str| if v == 9 { a } else { b };
            if inst && has_first {
                o.w(&format!("HI{s}{}{c}{}", q(diag_vers[0], "BK", "ABK"), sp.so(&diags[0].replace('.', ""), 30)));
                o.end(sp);
            } else if medical || (dental && has_first) {
                if diags.is_empty() {
                    return fail(INDEX_ERROR);
                }
                o.w(&format!("HI{s}{}{c}{}", q(diag_vers[0], "BK", "ABK"), sp.so(&diags[0].replace('.', ""), 30)));
                for k in 1..diags.len() {
                    if diags[k].is_empty() {
                        continue;
                    }
                    o.w(&format!("{s}{}{c}{}", q(diag_vers[k], "BF", "ABF"), sp.so(&diags[k].replace('.', ""), 30)));
                }
                o.end(sp);
            }
            if inst && has_first {
                o.w(&format!("HI{s}{}{c}{}", q(diag_vers[0], "PR", "APR"), sp.so(&diags[0].replace('.', ""), 30)));
                o.end(sp);
            }
            // ---- facility
            let mut send_facility = dental && (is_claim_connect(ch) || is_denti_cal(ch));
            let mut facility_prov = bill_prov.clone();
            let (mut fa1, mut fa2, mut fcity, mut fstate, mut fzip) = (ba1.clone(), ba2.clone(), bcity.clone(), bstate.clone(), bzip.clone());
            if let Some(st) = site.as_ref().filter(|x| x.prov_num > 0 && x.prov_num != bill_prov.prov_num) {
                facility_prov = lk.prov(st.prov_num);
                fa1 = st.address.clone();
                fa2 = st.address2.clone();
                fcity = st.city.clone();
                fstate = st.state.clone();
                fzip = st.zip.clone();
                send_facility = true;
            }
            if !facility_prov.is_not_person || claim.place_service == PlaceOfService::Office {
                send_facility = false;
            }
            let write_facility = |o: &mut Out| {
                o.w(&format!(
                    "NM1{s}77{s}2{s}{}{s}{s}{s}{s}{s}XX{s}{}",
                    sp.so(&facility_prov.l_name, 60),
                    sp.so(&facility_prov.national_prov_id, 80)
                ));
                o.end(sp);
                write_address(o, sp, &fa1, &fa2, &fcity, &fstate, &fzip, 2);
            };
            let prov_treat = lk.prov(claim.prov_treat);
            let prov_clinic_treat = prov_clinic_from_list(claim.prov_treat, clinic_num, &list_prov_clinics, true);
            // ---- 2310
            if medical {
                self.x837_nm1_dn(o, sp, &lk, claim.referring_prov);
                nm1_prov(o, sp, "82", &prov_treat);
                o.w(&format!("PRV{s}PE{s}PXC{s}{}", lk.taxonomy(&prov_treat)));
                o.end(sp);
                if send_facility {
                    write_facility(o);
                }
            }
            if inst {
                nm1_provider(o, sp, "71", &prov_treat.f_name, &prov_treat.mi, &prov_treat.l_name, &prov_treat.national_prov_id, false);
                o.w(&format!("PRV{s}AT{s}PXC{s}{}", lk.taxonomy(&prov_treat)));
                o.end(sp);
                if is_emdeon_medical(ch) && claim_procs.iter().any(|x| is_surgical(&x.code_sent)) {
                    nm1_provider(o, sp, "72", &prov_treat.f_name, &prov_treat.mi, &prov_treat.l_name, &prov_treat.national_prov_id, false);
                }
                if send_facility {
                    write_facility(o);
                }
                if claim.referring_prov != claim.prov_treat {
                    self.x837_nm1_dn(o, sp, &lk, claim.referring_prov);
                }
            }
            if dental {
                self.x837_nm1_dn(o, sp, &lk, claim.referring_prov);
                let send_treat = claim.prov_treat != claim.prov_bill || is_office_ally(ch) || is_washington_medicaid(ch, &carrier);
                if send_treat {
                    nm1_prov(o, sp, "82", &prov_treat);
                    o.w(&format!("PRV{s}PE{s}PXC{s}{}", lk.taxonomy(&prov_treat)));
                    o.end(sp);
                    if is_claim_connect(ch) || is_emdeon_dental(ch) || is_tesia(ch) || is_eds(ch) || is_vyne(ch) {
                        if let Some(pc) = prov_clinic_treat.as_ref().filter(|x| !x.state_license.is_empty()) {
                            o.w(&format!("REF{s}0B{s}{}", sp.so(&pc.state_license, 50)));
                            o.end(sp);
                        }
                    }
                    if is_emdeon_dental(ch) {
                        write_ref_g2_lu(o, sp, &lk, &prov_treat, &carrier.elect_id);
                    }
                }
                if send_facility {
                    write_facility(o);
                }
            }
            // ---- 2320 / 2330
            let mut claim_writeoff = 0.0;
            let mut other_cps: Vec<Vec<ClaimProc>> = Vec::new();
            let mut proc_wo: Vec<f64> = Vec::new();
            let mut proc_ded: Vec<f64> = Vec::new();
            let mut proc_paid: Vec<f64> = Vec::new();
            let mut has_adj = false;
            let mut cob = EclaimCobInsPaidBehavior(lk.pref("ClaimCobInsPaidBehavior").trim().parse().unwrap_or(0));
            if carrier.cob_ins_paid_behavior_override != EclaimCobInsPaidBehavior::Default {
                cob = carrier.cob_ins_paid_behavior_override;
            }
            let claim_level_cob = cob == EclaimCobInsPaidBehavior::ClaimLevel || cob == EclaimCobInsPaidBehavior::Both;
            let proc_level_cob = cob == EclaimCobInsPaidBehavior::ProcedureLevel || cob == EclaimCobInsPaidBehavior::Both;
            let paid_statuses = [ClaimProcStatus::CapClaim, ClaimProcStatus::Received, ClaimProcStatus::Supplemental];
            if let Some(op) = other_plan.as_ref() {
                o.w(&format!("SBR{s}{}{s}", if claim_is_primary { "S" } else { "P" }));
                o.w(&format!("{}{s}{}{s}", relat(claim.pat_relat2), sp.so(&op.group_num, 50)));
                if !op.group_num.is_empty() {
                    o.w(s);
                } else {
                    o.w(&format!("{}{s}", sp.so(&op.group_name, 60)));
                }
                o.w(&format!("{s}{s}{s}{s}{}", lk.filing_code(sp, op)));
                o.end(sp);
                let mut claim_ded = 0.0;
                let mut claim_paid = 0.0;
                let mut proc_nums: Vec<i64> = Vec::new();
                for cp in &claim_procs {
                    if !proc_nums.contains(&cp.proc_num) {
                        proc_nums.push(cp.proc_num);
                    }
                }
                let mut other_claim_nums: Vec<i64> = Vec::new();
                for x in &claim_proc_list {
                    if x.claim_num != claim.claim_num && paid_statuses.contains(&x.status) && proc_nums.contains(&x.proc_num) && !other_claim_nums.contains(&x.claim_num) {
                        other_claim_nums.push(x.claim_num);
                    }
                }
                let total_payment_procs: Vec<ClaimProc> = claim_proc_list.iter().filter(|x| other_claim_nums.contains(&x.claim_num) && x.proc_num == 0).cloned().collect();
                for t in &total_payment_procs {
                    claim_writeoff += t.write_off;
                    claim_ded += t.ded_applied;
                    claim_paid += t.ins_pay_amt;
                }
                for cp in &claim_procs {
                    other_cps.push(Vec::new());
                    let (mut w, mut d, mut p) = (0.0, 0.0, 0.0);
                    for k in &claim_proc_list {
                        if k.proc_num == cp.proc_num && k.ins_sub_num != cp.ins_sub_num && paid_statuses.contains(&k.status) {
                            has_adj = true;
                            claim_writeoff += k.write_off;
                            claim_ded += k.ded_applied;
                            claim_paid += k.ins_pay_amt;
                            other_cps.last_mut().unwrap().push(k.clone());
                            w += k.write_off;
                            d += k.ded_applied;
                            p += k.ins_pay_amt;
                        }
                    }
                    proc_wo.push(w);
                    proc_ded.push(d);
                    proc_paid.push(p);
                }
                let claim_pat_portion = (claim.claim_fee - claim_writeoff - claim_ded - claim_paid).max(0.0);
                if has_adj && !is_apex(ch) && claim_level_cob {
                    if claim_writeoff > 0.0 {
                        o.w(&format!("CAS{s}CO{s}45{s}{}", amount_no_leading(claim_writeoff)));
                        o.end(sp);
                    }
                    if claim_ded > 0.0 || claim_pat_portion > 0.0 {
                        o.w(&format!("CAS{s}PR"));
                        if claim_ded > 0.0 {
                            o.w(&format!("{s}1{s}{}{s}1", amount_no_leading(claim_ded)));
                        }
                        if claim_pat_portion > 0.0 {
                            o.w(&format!("{s}3{s}{}", amount_no_leading(claim_pat_portion)));
                        }
                        o.end(sp);
                    }
                    o.w(&format!("AMT{s}D{s}{}", amount_no_leading(claim_paid)));
                    o.end(sp);
                    o.w(&format!("AMT{s}EAF{s}{}", amount_no_leading(claim_pat_portion)));
                    o.end(sp);
                }
                if is_claim_connect(ch) || is_office_ally(ch) || is_eds(ch) || is_apex(ch) {
                    o.w(&format!("DMG{s}D8{s}{}{s}{}", ymd(other_subsc.birthdate), gender(other_subsc.gender)));
                    o.end(sp);
                }
                o.w(&format!(
                    "OI{s}{s}{s}{}{s}{s}{s}{}",
                    if lk.assignment_of_benefits(&claim, &other_sub) { "Y" } else { "N" },
                    if other_sub.release_info { "Y" } else { "I" }
                ));
                o.end(sp);
                let other_id = lk.subscriber_id(&pat_plans, &other_sub);
                o.w(&format!(
                    "NM1{s}IL{s}1{s}{}{s}{}{s}{}{s}{s}{s}MI{s}{}",
                    sp.so(&other_subsc.l_name, 60),
                    sp.so(&other_subsc.f_name, 35),
                    sp.so(&other_subsc.middle_i, 25),
                    sp.so(&other_id, 80)
                ));
                o.end(sp);
                write_address(o, sp, &other_subsc.address, &other_subsc.address2, &other_subsc.city, &other_subsc.state, &other_subsc.zip, 2);
                o.w(&format!("NM1{s}PR{s}2{s}"));
                if is_ems(ch) {
                    let emp = self.x837_employer(op.employer_num)?;
                    o.w(&format!("{}|{}{s}", sp.so(&other_carrier.carrier_name, 30), sp.so(&emp, 30)));
                } else if is_denti_cal(ch) {
                    o.w(&format!("DENTICAL{s}"));
                } else {
                    o.w(&format!("{}{s}", sp.so(&other_carrier.carrier_name, 60)));
                }
                o.w(&format!("{s}{s}{s}{s}PI{s}"));
                o.w(&sp.so2(&carrier_elect_id(&other_carrier, ch), 80, 2));
                o.end(sp);
                write_address(o, sp, &other_carrier.address, &other_carrier.address2, &other_carrier.city, &other_carrier.state, &other_carrier.zip, -1);
                if has_adj {
                    let date = other_cps.iter().flatten().chain(total_payment_procs.iter()).map(|x| x.date_cp).max().unwrap();
                    o.w(&format!("DTP{s}573{s}D8{s}{}", ymd(date)));
                    o.end(sp);
                }
            }
            // ---- service lines
            let separate_treat = lk.pref_bool("EclaimsSeparateTreatProv");
            for (j, cp) in claim_procs.iter().enumerate() {
                let proc = proc_from_list(&proc_list, cp.proc_num);
                let proc_code = self.x837_proc_code(&mut lk, proc.code_num)?;
                o.w(&format!("LX{s}{}", j + 1));
                o.end(sp);
                let mods = |o: &mut Out| {
                    let cn = !proc.claim_note.is_empty();
                    let (m1, m2, m3, m4) = (&proc.code_mod1, &proc.code_mod2, &proc.code_mod3, &proc.code_mod4);
                    if !m1.is_empty() || !m2.is_empty() || !m3.is_empty() || !m4.is_empty() || cn {
                        o.w(&format!("{c}{}", sp.so(m1, -1)));
                    }
                    if !m2.is_empty() || !m3.is_empty() || !m4.is_empty() || cn {
                        o.w(&format!("{c}{}", sp.so(m2, -1)));
                    }
                    if !m3.is_empty() || !m4.is_empty() || cn {
                        o.w(&format!("{c}{}", sp.so(m3, -1)));
                    }
                    if !m4.is_empty() || cn {
                        o.w(&format!("{c}{}", sp.so(m4, -1)));
                    }
                    if cn {
                        o.w(&format!("{c}{}", sp.so(&proc.claim_note, 80)));
                    }
                };
                let diag_pointers = |o: &mut Out| {
                    let mut matched = 0;
                    for (d, code) in diags.iter().enumerate() {
                        if code.is_empty() {
                            continue;
                        }
                        if *code == proc.diagnostic_code || *code == proc.diagnostic_code2 || *code == proc.diagnostic_code3 || *code == proc.diagnostic_code4 {
                            if matched > 0 {
                                o.w(c);
                            }
                            o.w(&(d + 1).to_string());
                            matched += 1;
                        }
                    }
                };
                if medical {
                    o.w(&format!("SV1{s}HC{c}{}", sp.so(&cp.code_sent, -1)));
                    mods(o);
                    o.w(&format!("{s}{}{s}", net_g(cp.fee_billed)));
                    o.w(&format!("{}{s}", if proc.unit_qty_type == ProcUnitQtyType::MinutesAnesth { "MJ" } else { "UN" }));
                    o.w(&format!("{}{s}", proc.unit_qty));
                    if proc.place_service != claim.place_service {
                        o.w(place_service_code(proc.place_service));
                    }
                    o.w(&format!("{s}{s}"));
                    if proc.diagnostic_code.is_empty() {
                        if diags.is_empty() {
                            return fail(INDEX_ERROR);
                        }
                        if !diags[0].is_empty() {
                            o.w("1");
                        }
                    } else {
                        diag_pointers(o);
                    }
                    if proc.urgency == ProcUrgency::Emergency {
                        o.w(&format!("{s}{s}Y"));
                    }
                    o.end(sp);
                } else if inst {
                    o.w(&format!("SV2{s}{}{s}HC{c}{}", sp.so(&proc.rev_code, 48), sp.so(&cp.code_sent, -1)));
                    mods(o);
                    o.w(&format!("{s}{}{s}", net_g(cp.fee_billed)));
                    o.w(&format!("{}{s}", if proc.unit_qty_type == ProcUnitQtyType::Days { "DA" } else { "UN" }));
                    o.w(&proc.unit_qty.to_string());
                    o.end(sp);
                } else if dental {
                    o.w(&format!("SV3{s}AD{c}{}", sp.so(&cp.code_sent, 5)));
                    mods(o);
                    o.w(&format!("{s}{}", net_g(cp.fee_billed)));
                    let place = if proc.place_service != claim.place_service { place_service_code(proc.place_service) } else { "" };
                    let ar = area(&proc, &proc_code);
                    let unit_qty = proc.unit_qty.max(1);
                    let include_units = unit_qty >= 2 || is_colorado_medicaid(ch) || is_washington_medicaid(ch, &carrier);
                    let diag_included = proc.icd_version != 9
                        && (!proc.diagnostic_code.is_empty() || !proc.diagnostic_code2.is_empty() || !proc.diagnostic_code3.is_empty() || !proc.diagnostic_code4.is_empty());
                    let pros = !proc.prosthesis.is_empty();
                    if !place.is_empty() || !ar.is_empty() || pros || include_units || diag_included {
                        o.w(&format!("{s}{place}"));
                    }
                    if !ar.is_empty() || pros || include_units || diag_included {
                        o.w(&format!("{s}{ar}"));
                    }
                    if pros || include_units || diag_included {
                        o.w(&format!("{s}{}", proc.prosthesis));
                    }
                    if include_units || diag_included {
                        o.w(s);
                        if include_units {
                            o.w(&unit_qty.to_string());
                        }
                    }
                    if diag_included {
                        o.w(&format!("{s}{s}{s}{s}{s}"));
                        diag_pointers(o);
                    }
                    o.end(sp);
                    if proc_code.treat_area == TreatmentArea::Tooth {
                        o.w(&format!("TOO{s}JP{s}{}", proc.tooth_num));
                        o.end(sp);
                    } else if proc_code.treat_area == TreatmentArea::Surf {
                        o.w(&format!("TOO{s}JP{s}{}{s}", proc.tooth_num));
                        let surfs = surf_tidy_for_claims(&proc.surf, &proc.tooth_num);
                        for (k, ch_) in surfs.chars().enumerate() {
                            if k > 0 {
                                o.w(c);
                            }
                            o.w(&ch_.to_string());
                        }
                        o.end(sp);
                    } else if proc_code.treat_area == TreatmentArea::ToothRange || proc_code.area_also_tooth_range {
                        for t in proc.tooth_range.split(',') {
                            o.w(&format!("TOO{s}JP{s}{t}"));
                            o.end(sp);
                        }
                    }
                }
                // DTP 472
                if claim.claim_type != "PreAuth" {
                    let use_date = medical || cp.proc_date != claim.date_service || is_apex(ch) || is_inmediata(ch);
                    if use_date {
                        o.w(&format!("DTP{s}472{s}D8{s}{}", ymd(cp.proc_date)));
                        o.end(sp);
                    }
                }
                if proc.prosthesis == "R" {
                    o.w(&format!("DTP{s}{}{s}D8{s}{}", if proc.is_date_prosth_est { "139" } else { "441" }, ymd(proc.date_original_prosth)));
                    o.end(sp);
                }
                // REF 6R
                let ord = ordinal(claim.ins_sub_num, &pat_plans);
                let mut ref02 = format!("x{}/{}/{}", proc.proc_num, ord, ins_plan.plan_num);
                if ref02.len() > 30 {
                    let overflow = ref02.len() - 30;
                    let pn = ins_plan.plan_num.to_string();
                    let right = pn.get(overflow..).unwrap_or("");
                    ref02 = format!("y{}/{}/{}", proc.proc_num, ord, right);
                }
                o.w(&format!("REF{s}6R{s}{ref02}"));
                o.end(sp);
                let mut prov_treat_proc = prov_treat.clone();
                let mut prov_clinic_proc = prov_clinic_treat.clone();
                if medical && claim.prov_treat != proc.prov_num && separate_treat {
                    prov_treat_proc = lk.prov(proc.prov_num);
                    prov_clinic_proc = self.x837_prov_clinic(proc.prov_num, clinic_num)?;
                }
                let prov_order_proc = if medical { lk.ordering_prov(&claim, &carrier, &proc, &prov_treat_proc) } else { None };
                if medical && claim.is_outside_lab {
                    let mut prov_id = prov_clinic_proc.as_ref().map(|x| x.state_license.clone()).unwrap_or_default();
                    if prov_id.is_empty() {
                        prov_id = prov_order_proc.as_ref().unwrap_or(&prov_treat_proc).national_prov_id.clone();
                    }
                    o.w(&format!("PS1{s}{prov_id}{s}{fee_f2}"));
                    o.end(sp);
                }
                if (medical || inst) && !proc_code.drug_ndc.is_empty() && proc.drug_qty > 0.0 {
                    o.w(&format!("LIN{s}{s}N4{s}{}", proc_code.drug_ndc));
                    o.end(sp);
                    o.w(&format!("CTP{s}{s}{s}{s}{}{s}{}", net_g_f32(proc.drug_qty), drug_unit_code(proc.drug_unit)));
                    o.end(sp);
                }
                if medical {
                    if claim.prov_treat != proc.prov_num && separate_treat {
                        nm1_prov(o, sp, "82", &prov_treat_proc);
                        o.w(&format!("PRV{s}PE{s}PXC{s}{}", lk.taxonomy(&prov_treat_proc)));
                        o.end(sp);
                        o.w(&format!("REF{s}0B{s}{}", sp.so(prov_clinic_proc.as_ref().map_or("", |x| x.state_license.as_str()), 50)));
                        o.end(sp);
                    }
                    if claim.is_outside_lab {
                        nm1_prov(o, sp, "82", prov_order_proc.as_ref().unwrap_or(&prov_treat_proc));
                        if let Some(pc) = prov_clinic_proc.as_ref().filter(|x| !x.state_license.is_empty()) {
                            o.w(&format!("REF{s}0B{s}{}", sp.so(&pc.state_license, 50)));
                            o.end(sp);
                        }
                    }
                    if let Some(po) = prov_order_proc.as_ref().filter(|x| !x.is_not_person) {
                        nm1_prov(o, sp, "DK", po);
                        write_address(o, sp, &ba1, &ba2, &bcity, &bstate, &bzip, 2);
                        o.w(&format!("PER{s}IC{s}{}{s}TE{s}", sp.so(&lk.pref("PracticeTitle"), 60)));
                        if let Some(cl) = clinic.as_ref() {
                            o.w(&sp.so(&cl.phone, 256));
                        } else {
                            o.w(&sp.so(&lk.pref("PracticePhone"), 256));
                        }
                        o.end(sp);
                    }
                }
                if inst {
                    if is_emdeon_medical(ch) && separate_treat && claim.prov_treat != proc.prov_num && is_surgical(&cp.code_sent) {
                        let p = lk.prov(proc.prov_num);
                        nm1_provider(o, sp, "72", &p.f_name, &p.mi, &p.l_name, &p.national_prov_id, false);
                    }
                    if claim.prov_treat != proc.prov_num && separate_treat {
                        let p = lk.prov(proc.prov_num);
                        let pc = self.x837_prov_clinic(proc.prov_num, clinic_num)?;
                        nm1_provider(o, sp, "82", &p.f_name, &p.mi, &p.l_name, &p.national_prov_id, false);
                        o.w(&format!("REF{s}0B{s}{}", sp.so(pc.as_ref().map_or("", |x| x.state_license.as_str()), 50)));
                        o.end(sp);
                    }
                }
                if dental && claim.prov_treat != proc.prov_num && separate_treat {
                    let p = lk.prov(proc.prov_num);
                    let pc = self.x837_prov_clinic(proc.prov_num, clinic_num)?;
                    nm1_prov(o, sp, "82", &p);
                    o.w(&format!("PRV{s}PE{s}PXC{s}{}", lk.taxonomy(&p)));
                    o.end(sp);
                    if !is_denti_cal(ch) {
                        if let Some(pc) = pc.as_ref().filter(|x| !x.state_license.is_empty()) {
                            o.w(&format!("REF{s}0B{s}{}", sp.so(&pc.state_license, 50)));
                            o.end(sp);
                        }
                    }
                }
                // 2430
                if has_adj && (is_apex(ch) || proc_level_cob) {
                    for other in &other_cps[j] {
                        o.w(&format!(
                            "SVD{s}{}{s}{}{s}AD{c}{}{s}{s}{}",
                            sp.so2(&carrier_elect_id(&other_carrier, ch), 80, 2),
                            amount_no_leading(other.ins_pay_amt),
                            proc_code.proc_code,
                            sp.so(&proc.unit_qty.to_string(), 15)
                        ));
                        o.end(sp);
                    }
                }
                if has_adj && (is_apex(ch) || proc_level_cob) {
                    let portion = (cp.fee_billed - proc_wo[j] - proc_ded[j] - proc_paid[j]).max(0.0);
                    if proc_wo[j] > 0.0 || (is_claim_connect(ch) && claim_writeoff > 0.0) {
                        o.w(&format!("CAS{s}CO{s}45{s}{}", amount_no_leading(proc_wo[j])));
                        o.end(sp);
                    }
                    if proc_ded[j] > 0.0 {
                        o.w(&format!("CAS{s}PR{s}1{s}{}{s}1", amount_no_leading(proc_ded[j])));
                        o.end(sp);
                    }
                    if portion > 0.0 {
                        o.w(&format!("CAS{s}PR{s}3{s}{}", amount_no_leading(portion)));
                        o.end(sp);
                    }
                }
                if has_adj && !is_apex(ch) && proc_level_cob {
                    let mut claims_cur: Vec<i64> = Vec::new();
                    for x in &claim_proc_list {
                        if x.claim_num != claim.claim_num && paid_statuses.contains(&x.status) && x.proc_num == proc.proc_num && !claims_cur.contains(&x.claim_num) {
                            claims_cur.push(x.claim_num);
                        }
                    }
                    let date = other_cps
                        .iter()
                        .flatten()
                        .filter(|x| x.proc_num == proc.proc_num)
                        .chain(claim_proc_list.iter().filter(|x| claims_cur.contains(&x.claim_num) && x.proc_num == 0))
                        .map(|x| x.date_cp)
                        .max()
                        .unwrap_or(cd_model::table::MIN_DATE);
                    o.w(&format!("DTP{s}573{s}D8{s}{}", ymd(date)));
                    o.end(sp);
                }
            }
        }
        o.w(&format!("SE{s}{}{s}{transaction_num:04}", o.seg + 1));
        o.end(sp);
        o.w(&format!("GE{s}{transaction_num}{s}{group_control}{}", sp.e));
        Ok(())
    }

    fn x837_employer(&mut self, num: i64) -> Result<String> {
        if num == 0 {
            return Ok(String::new());
        }
        Ok(self.db.select_one::<Employer>(num)?.map(|e| e.emp_name).unwrap_or_default())
    }

    /// ProviderClinics.GetOneOrDefault.
    fn x837_prov_clinic(&mut self, prov: i64, clinic: i64) -> Result<Option<ProviderClinic>> {
        let list = self.db.select::<ProviderClinic>("WHERE ProvNum = ?", (prov,))?;
        Ok(prov_clinic_from_list(prov, clinic, &list, true))
    }

    /// Procedures.GetProcsFromClaimProcs.
    fn x837_procs_of(&mut self, cps: &[ClaimProc]) -> Result<Vec<Procedure>> {
        if cps.is_empty() {
            return Ok(Vec::new());
        }
        let list = cps.iter().map(|x| x.proc_num.to_string()).collect::<Vec<_>>().join(",");
        Ok(self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({list})"), ())?)
    }

    /// WriteNM1_DN: a referring doctor who is a person.
    fn x837_nm1_dn(&mut self, o: &mut Out, sp: &Sep, lk: &Lookups, referring: i64) {
        let Some(r) = lk.referral(referring) else { return };
        if !r.is_doctor || r.not_person {
            return;
        }
        nm1_provider(o, sp, "DN", &r.f_name, &r.m_name, &r.l_name, &r.national_prov_id, false);
    }

    /// X837_5010.Validate: (MissingData, Warnings, ErrorsPreventingSave) for one claim.
    pub fn x837_validate(&mut self, ch: &Clearinghouse, claim_num: i64, skip_ub04: bool) -> Result<(String, String, String)> {
        let mut strb = String::new();
        let mut warning = String::new();
        let comma = |b: &mut String| {
            if !b.is_empty() {
                b.push_str(", ");
            }
        };
        let comma1 = |b: &mut String| {
            if !b.is_empty() {
                b.push(',');
            }
        };
        let lk = self.x837_lookups()?;
        let Some(claim) = self.db.select_one::<Claim>(claim_num)? else {
            return fail(NULL_REF);
        };
        let clinic = if lk.clinics_on && claim.clinic_num != 0 { self.db.select_one::<Clinic>(claim.clinic_num)? } else { None };
        // X12Validate.ISA
        let isa_ok = |x: &str| ["01", "14", "20", "27", "28", "29", "30", "33", "ZZ"].contains(&x);
        if !isa_ok(&ch.isa05) {
            comma1(&mut strb);
            strb += "Clearinghouse ISA05";
        }
        if !ch.sender_tin.is_empty() {
            if ch.sender_tin.chars().count() < 2 {
                comma1(&mut strb);
                strb += "Clearinghouse SenderTIN";
            }
            if ch.sender_name.is_empty() {
                comma1(&mut strb);
                strb += "Clearinghouse Sender Name";
            }
            if !rx!(r"^\d{10}\n?\z").is_match(&ch.sender_telephone) {
                comma1(&mut strb);
                strb += "Clearinghouse Sender Phone";
            }
        }
        if !isa_ok(&ch.isa07) {
            comma1(&mut strb);
            strb += "Clearinghouse ISA07";
        }
        if ch.isa08.chars().count() < 2 {
            comma1(&mut strb);
            strb += "Clearinghouse ISA08";
        }
        if ch.isa15 != "T" && ch.isa15 != "P" {
            comma1(&mut strb);
            strb += "Clearinghouse ISA15";
        }
        if ch.gs03.chars().count() < 2 {
            comma(&mut strb);
            strb += "Clearinghouse GS03";
        }
        // Claims.GetX12TransactionInfo, just for the billing provider.
        let items = self.db.rows(
            "SELECT claim.ProvBill FROM claim,insplan,inssub,carrier WHERE claim.PlanNum=insplan.PlanNum AND claim.InsSubNum=inssub.InsSubNum \
             AND carrier.CarrierNum=insplan.CarrierNum AND claim.ClaimNum IN (?)",
            (claim_num,),
        )?;
        if items.is_empty() {
            comma(&mut strb);
            strb += "Claim not found.";
            return Ok((strb, String::new(), String::new()));
        }
        let prov_bill_num = items[0][0].as_i64();
        let first = lk.providers.first().cloned().unwrap_or_default();
        let bill_prov = lk.providers.iter().find(|p| p.prov_num == prov_bill_num).cloned().unwrap_or_else(|| first.clone());
        let treat_prov = lk.providers.iter().find(|p| p.prov_num == claim.prov_treat).cloned().unwrap_or_else(|| first.clone());
        let referral = lk.referral(claim.referring_prov);
        let ins_plan = self.db.select_one::<InsPlan>(claim.plan_num)?.unwrap_or_default();
        let sub = if claim.ins_sub_num == 0 { InsSub::default() } else { self.db.select_one::<InsSub>(claim.ins_sub_num)?.unwrap_or_default() };
        let pat_plans = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (claim.pat_num,))?;
        let ref_np = referral.as_ref().is_some_and(|r| r.is_doctor && r.not_person);
        let med = claim.med_type;
        if med == EnumClaimMedType::Medical {
            if ref_np {
                comma(&mut strb);
                strb += "Referring Prov must be a person.";
            }
        } else if med == EnumClaimMedType::Institutional {
            if ref_np && claim.referring_prov != claim.prov_treat {
                comma(&mut strb);
                strb += "Referring Prov must be a person.";
            }
            if !bill_prov.is_not_person {
                comma(&mut strb);
                strb += "Billing Prov cannot be a person.";
            }
        } else if med == EnumClaimMedType::Dental && ref_np {
            comma(&mut strb);
            strb += "Referring Prov must be a person.";
        }
        // X12Validate.BillProv
        if bill_prov.l_name.is_empty() {
            comma1(&mut strb);
            strb += "Billing Prov LName";
        }
        if !bill_prov.is_not_person && bill_prov.f_name.is_empty() {
            comma1(&mut strb);
            strb += "Billing Prov FName";
        }
        if !rx!(r"^[0-9]{9}\n?\z").is_match(&bill_prov.ssn) {
            comma1(&mut strb);
            strb += "Billing Prov SSN/TIN must be a 9 digit number";
        }
        if !npi_ok(&bill_prov.national_prov_id) {
            comma1(&mut strb);
            strb += "Billing Prov NPI must be a 10 digit number with an optional prefix of 80840";
        }
        if !bill_prov.taxonomy_code_override.is_empty() && bill_prov.taxonomy_code_override.chars().count() != 10 {
            comma1(&mut strb);
            strb += "Billing Prov Taxonomy Code must be 10 characters";
        }
        if !bill_prov.is_not_person {
            let f = non_an(&bill_prov.f_name);
            if !f.is_empty() {
                comma1(&mut strb);
                strb += &format!("Billing Prov First Name contains invalid characters: {f}");
            }
            let m = non_an(&bill_prov.mi);
            if !m.is_empty() {
                comma1(&mut strb);
                strb += &format!("Billing Prov MI contains invalid characters: {m}");
            }
        }
        let l = non_an(&bill_prov.l_name);
        if !l.is_empty() {
            comma1(&mut strb);
            strb += &format!("Billing Prov Last Name contains invalid characters: {l}");
        }
        if is_emdeon_medical(ch) {
            if !bill_prov.is_not_person && !rx!(r"^[A-Za-z ']+\n?\z").is_match(&bill_prov.f_name) {
                comma(&mut strb);
                strb += "Billing Prov FName may contain letters spaces and apostrophes only";
            }
            if !rx!(r"^[A-Za-z ']+\n?\z").is_match(&bill_prov.l_name) {
                comma(&mut strb);
                strb += "Billing Prov LName may contain letters spaces and apostrophes only";
            }
            if !bill_prov.is_not_person && !rx!(r"^[A-Za-z ']*\n?\z").is_match(&bill_prov.mi) {
                comma(&mut strb);
                strb += "Billing Prov Middle Name may contain letters spaces and apostrophes only";
            }
        }
        let validate_clinic = |strb: &mut String, cl: &Clinic| {
            if cl.use_bill_addr_on_claims {
                if cl.billing_city.trim().chars().count() < 2 {
                    comma1(strb);
                    *strb += "Clinic Billing City";
                }
                if cl.billing_state.trim().chars().count() != 2 {
                    comma1(strb);
                    *strb += "Clinic Billing State(2 char)";
                }
                if !zip_ok(cl.billing_zip.trim()) {
                    comma1(strb);
                    *strb += "Clinic Billing Zip";
                }
            } else {
                if cl.address.trim().is_empty() {
                    comma1(strb);
                    *strb += "Clinic Address";
                }
                if cl.city.trim().chars().count() < 2 {
                    comma1(strb);
                    *strb += "Clinic City";
                }
                if cl.state.trim().chars().count() != 2 {
                    comma1(strb);
                    *strb += "Clinic State(2 char)";
                }
                if !zip_ok(cl.zip.trim()) {
                    comma1(strb);
                    *strb += "Clinic Zip";
                }
            }
            if cl.phone.chars().count() != 10 {
                comma1(strb);
                *strb += "Clinic Phone";
            }
        };
        if let Some(cl) = clinic.as_ref().filter(|x| x.use_bill_addr_on_claims) {
            validate_clinic(&mut strb, cl);
            if zip5_only(&cl.billing_zip) {
                comma(&mut strb);
                strb += "Clinic billing zip must contain nine digits.";
            }
            if has_po_box(&cl.billing_address) {
                comma(&mut strb);
                strb += "Clinic billing address cannot be a P.O. BOX when used for e-claims.";
            }
        } else if lk.pref_bool("UseBillingAddressOnClaims") {
            if lk.pref("PracticePhone").chars().count() != 10 {
                comma1(&mut strb);
                strb += "Practice Phone";
            }
            if lk.pref("PracticeBillingAddress").trim().is_empty() {
                comma1(&mut strb);
                strb += "Practice Billing Address";
            }
            if lk.pref("PracticeBillingCity").trim().chars().count() < 2 {
                comma1(&mut strb);
                strb += "Practice Billing City";
            }
            if lk.pref("PracticeBillingST").trim().chars().count() != 2 {
                comma1(&mut strb);
                strb += "Practice Billing State(2 char)";
            }
            if !zip_ok(lk.pref("PracticeBillingZip").trim()) {
                comma1(&mut strb);
                strb += "Practice Billing Zip";
            }
            if zip5_only(&lk.pref("PracticeBillingZip")) {
                comma(&mut strb);
                strb += "Practice billing zip must contain nine digits";
            }
            if has_po_box(&lk.pref("PracticeBillingAddress")) {
                comma(&mut strb);
                strb += "Practice billing address cannot be a P.O. BOX when used for e-claims.";
            }
        } else if let Some(cl) = clinic.as_ref() {
            validate_clinic(&mut strb, cl);
            if zip5_only(&cl.zip) {
                comma(&mut strb);
                strb += "Clinic zip must contain nine digits.";
            }
            if has_po_box(&cl.address) {
                comma(&mut strb);
                strb += "Clinic address cannot be a P.O. BOX when used for e-claims.";
            }
        } else {
            if lk.pref("PracticePhone").chars().count() != 10 {
                comma1(&mut strb);
                strb += "Practice Phone";
            }
            if lk.pref("PracticeAddress").trim().is_empty() {
                comma1(&mut strb);
                strb += "Practice Address";
            }
            if lk.pref("PracticeCity").trim().chars().count() < 2 {
                comma1(&mut strb);
                strb += "Practice City";
            }
            if lk.pref("PracticeST").trim().chars().count() != 2 {
                comma1(&mut strb);
                strb += "Practice State(2 char)";
            }
            if !zip_ok(lk.pref("PracticeZip").trim()) {
                comma1(&mut strb);
                strb += "Practice Zip";
            }
            if zip5_only(&lk.pref("PracticeZip")) {
                comma(&mut strb);
                strb += "Practice zip must contain nine digits";
            }
            if has_po_box(&lk.pref("PracticeAddress")) {
                comma(&mut strb);
                strb += "Practice address cannot be a P.O. BOX when used for e-claims.";
            }
        }
        match clinic.as_ref().filter(|x| !x.pay_to_address.is_empty()) {
            None => {
                if !lk.pref("PracticePayToAddress").trim().is_empty() {
                    if lk.pref("PracticePayToCity").trim().chars().count() < 2 {
                        comma(&mut strb);
                        strb += "Practice Pay To City";
                    }
                    if lk.pref("PracticePayToST").trim().chars().count() != 2 {
                        comma(&mut strb);
                        strb += "Practice Pay To State";
                    }
                    if zip5_only(&lk.pref("PracticePayToZip")) {
                        comma(&mut strb);
                        strb += "Practice Pay To zip must contain nine digits";
                    }
                }
            }
            Some(cl) => {
                if cl.pay_to_city.trim().chars().count() < 2 {
                    comma(&mut strb);
                    strb += "Clinic Pay To City";
                }
                if cl.pay_to_state.trim().chars().count() != 2 {
                    comma(&mut strb);
                    strb += "Clinic Pay To State";
                }
                if zip5_only(cl.pay_to_zip.trim()) {
                    comma(&mut strb);
                    strb += "Clinic Pay To zip must contain nine digits";
                }
            }
        }
        if treat_prov.l_name.is_empty() {
            comma(&mut strb);
            strb += "Treating Prov LName";
        }
        if treat_prov.f_name.is_empty() && !treat_prov.is_not_person {
            comma(&mut strb);
            strb += "Treating Prov FName";
        }
        if treat_prov.national_prov_id.chars().count() < 2 {
            comma(&mut strb);
            strb += "Treating Prov NPI";
        }
        if !treat_prov.taxonomy_code_override.is_empty() && treat_prov.taxonomy_code_override.chars().count() != 10 {
            comma(&mut strb);
            strb += "Treating Prov Taxonomy Code must be 10 characters";
        }
        if !npi_ok(&treat_prov.national_prov_id) {
            comma(&mut strb);
            strb += "Treating Prov NPI for claim must be a 10 digit number with an optional prefix of 80840";
        }
        if med == EnumClaimMedType::Dental && claim.place_service != PlaceOfService::Office && is_claim_connect(ch) && !bill_prov.is_not_person {
            comma(&mut strb);
            strb += "Billing/Facility Prov cannot be a person when claim Place of Service is not Office";
        }
        if lk.pref("PracticeTitle").is_empty() {
            comma(&mut strb);
            strb += "Practice Title";
        }
        if !sub.release_info {
            comma(&mut strb);
            strb += "InsPlan Release of Info";
        }
        let carrier = self.db.select_one::<Carrier>(ins_plan.carrier_num)?.unwrap_or_default();
        let pat_plan = pat_plans.iter().find(|p| p.ins_sub_num == claim.ins_sub_num);
        let mut warned_pat_id = false;
        let uses_pat_id = lk.pref_bool("EclaimsSubscIDUsesPatID");
        if pat_plan.is_some_and(|p| !p.pat_id.is_empty()) && !uses_pat_id {
            comma(&mut strb);
            strb += "Cannot use Optional Patient ID unless the preference 'On e-claims, use Optional Patient ID instead of Subscriber ID' is checked";
            warned_pat_id = true;
        }
        if is_denti_cal(ch) {
            let sp = Sep { s: "*".into(), c: ":".into(), e: "~\r\n".into() };
            if lk.filing_code(&sp, &ins_plan) != "MC" {
                comma(&mut strb);
                strb += "InsPlan Filing Code must be Medicaid for Denti-Cal";
            }
            if sub.subscriber != claim.pat_num && !self.x837_clones(claim.pat_num, sub.subscriber)? {
                comma(&mut strb);
                strb += "Subscriber must be the same as the patient for Denti-Cal";
            }
            if claim.pat_relat != Relat::Self_ {
                comma(&mut strb);
                strb += "Insurance relationship must be self for Denti-Cal";
            }
        }
        validate_carrier(&mut strb, &carrier, "");
        if lk.elect_id(&carrier.elect_id).is_some_and(|e| e.is_medicaid) && bill_prov.medicaid_id.is_empty() {
            comma(&mut strb);
            strb += "BillProv Medicaid ID";
        }
        let patient = self.db.select_one::<Patient>(claim.pat_num)?.unwrap_or_default();
        if claim.plan_num2 > 0 {
            let plan2 = self.db.select_one::<InsPlan>(claim.plan_num2)?.unwrap_or_default();
            let sub2 = if claim.ins_sub_num2 == 0 { InsSub::default() } else { self.db.select_one::<InsSub>(claim.ins_sub_num2)?.unwrap_or_default() };
            if lk.subscriber_id(&pat_plans, &sub2).chars().count() < 2 {
                comma(&mut strb);
                strb += "Other Insurance SubscriberID";
            }
            let subscriber2 = self.db.select_one::<Patient>(sub2.subscriber)?.unwrap_or_default();
            if subscriber2.pat_num != patient.pat_num {
                validate_subscriber(&mut strb, &subscriber2, "Secondary Subscriber");
            }
            if year(subscriber2.birthdate) < 1880 {
                comma(&mut strb);
                strb += "Other Insurance Subscriber Birthdate";
            }
            let other_carrier = self.db.select_one::<Carrier>(plan2.carrier_num)?.unwrap_or_default();
            validate_carrier(&mut strb, &other_carrier, "Other Insurance ");
            if claim.pat_num != sub2.subscriber && claim.pat_relat2 == Relat::Self_ && !self.x837_clones(claim.pat_num, sub2.subscriber)? {
                comma(&mut strb);
                strb += "Other Insurance Relationship";
            }
            let pp2 = pat_plans.iter().find(|p| p.ins_sub_num == claim.ins_sub_num2);
            if pp2.is_some_and(|p| !p.pat_id.is_empty()) && !uses_pat_id && !warned_pat_id {
                comma(&mut strb);
                strb += "Cannot use Optional Patient ID unless the preference 'On e-claims, use Optional Patient ID instead of Subscriber ID' is checked";
            }
        } else if claim.claim_type == "S" {
            comma(&mut strb);
            strb += "Secondary claim missing other insurance";
        }
        if lk.subscriber_id(&pat_plans, &sub).chars().count() < 2 {
            comma(&mut strb);
            strb += "SubscriberID";
        }
        let subscriber = self.db.select_one::<Patient>(sub.subscriber)?.unwrap_or_default();
        if subscriber.pat_num != patient.pat_num {
            validate_subscriber(&mut strb, &subscriber, "Subscriber");
        }
        if year(subscriber.birthdate) < 1880 {
            comma(&mut strb);
            strb += "Subscriber Birthdate";
        }
        if claim.pat_num != sub.subscriber && claim.pat_relat == Relat::Self_ && !self.x837_clones(claim.pat_num, sub.subscriber)? {
            comma(&mut strb);
            strb += "Claim Relationship";
        }
        if patient.address.trim().is_empty() {
            comma(&mut strb);
            strb += "Patient Address";
        }
        if patient.city.trim().chars().count() < 2 {
            comma(&mut strb);
            strb += "Patient City";
        }
        if patient.state.trim().chars().count() != 2 {
            comma(&mut strb);
            strb += "Patient State";
        }
        if !zip_ok(patient.zip.trim()) {
            comma(&mut strb);
            strb += "Patient Zip";
        }
        if year(patient.birthdate) < 1880 {
            comma(&mut strb);
            strb += "Patient Birthdate";
        }
        if claim.accident_related == "A" && claim.accident_st.chars().count() != 2 {
            comma(&mut strb);
            strb += "Auto accident State";
        }
        let mut pwk_needed = claim.attached_flags != "Mail";
        if claim.radiographs > 0 || claim.attached_images > 0 || claim.attached_models > 0 {
            pwk_needed = true;
        }
        if claim.attached_flags.contains("Mail") && pwk_needed {
            comma1(&mut warning);
            warning += "Attachments set to Mail";
        }
        if pwk_needed && claim.attachment_id.is_empty() {
            comma1(&mut warning);
            warning += "Attachment ID missing";
        }
        // ClaimSendQueueItem.HasIcd9, as Claims.GetQueueList works it out.
        let has_icd9 = !self
            .db
            .rows(
                "SELECT 1 FROM claimproc JOIN procedurelog ON procedurelog.ProcNum=claimproc.ProcNum WHERE claimproc.ClaimNum = ? AND procedurelog.IcdVersion=9 \
                 AND TRIM(CONCAT(procedurelog.DiagnosticCode,procedurelog.DiagnosticCode2,procedurelog.DiagnosticCode3,procedurelog.DiagnosticCode4))!='' LIMIT 1",
                (claim_num,),
            )?
            .is_empty();
        if has_icd9 {
            comma1(&mut warning);
            warning += "Claim has procedures with ICD-9 codes";
        }
        if claim.attached_flags.contains("Unsup") {
            comma1(&mut warning);
            warning += "Payer does not support attachments";
        }
        if !pwk_needed && !claim.attachment_id.is_empty() {
            comma(&mut strb);
            strb += "Attachment type missing";
        }
        if med == EnumClaimMedType::Institutional && !skip_ub04 {
            if claim.uniform_bill_type.chars().count() != 3 {
                comma(&mut strb);
                strb += "BillType";
            }
            if claim.admission_type_code.chars().count() != 1 {
                comma(&mut strb);
                strb += "AdmissionType";
            }
            if claim.admission_source_code.chars().count() != 1 {
                comma(&mut strb);
                strb += "AdmissionSource";
            }
            if claim.patient_status_code.chars().count() != 2 {
                comma(&mut strb);
                strb += "PatientStatusCode";
            }
        }
        if claim.claim_type != "PreAuth" && year(claim.date_service) < 1880 {
            comma(&mut strb);
            strb += "DateService";
        }
        if (med == EnumClaimMedType::Institutional || med == EnumClaimMedType::Medical) && !claim.pre_auth_string.is_empty() {
            comma(&mut strb);
            strb += "Predeterm number not allowed";
        }
        if claim.correction_type != ClaimCorrectionType::Original && claim.orig_ref_num.trim().is_empty() {
            comma(&mut strb);
            strb += "Original reference num needed when correction type is not set to original";
        }
        let ub: Vec<char> = claim.uniform_bill_type.chars().collect();
        if ub.len() > 2 && matches!(ub[2], '6' | '7' | '8') && claim.orig_ref_num.trim().is_empty() {
            comma(&mut strb);
            strb += "Original reference num needed when type of bill ends in 6, 7 or 8";
        }
        if claim.claim_identifier.trim().is_empty() {
            comma(&mut strb);
            strb += "Claim identifier missing open Edit Claim window and save to fix";
        } else {
            let preauth = if claim.claim_type == "PreAuth" { " AND ClaimType='PreAuth'" } else { " AND ClaimType!='PreAuth'" };
            let n = self.db.rows(&format!("SELECT COUNT(*) FROM claim WHERE ClaimIdentifier=? AND ClaimNum<>?{preauth}"), (claim.claim_identifier.clone(), claim.claim_num))?;
            if n[0][0].as_i64() != 0 {
                comma(&mut strb);
                strb += "Claim identifier already in use for another claim";
            }
        }
        let mut cp_list = self.db.select::<ClaimProc>("WHERE ClaimNum IN(?)", (claim.claim_num,))?;
        cp_list.sort_by_key(|x| x.line_number);
        let claim_procs = for_send_claim(&cp_list, claim.claim_num);
        if claim_procs.is_empty() {
            comma(&mut strb);
            strb += NO_PROCEDURES;
        }
        if med == EnumClaimMedType::Institutional && claim_procs.len() > 999 {
            comma(&mut strb);
            strb += "More than 999 procedures create multiple claims instead";
        }
        if (med == EnumClaimMedType::Medical || med == EnumClaimMedType::Dental) && claim_procs.len() > 50 {
            comma(&mut strb);
            strb += "More than 50 procedures create multiple claims instead";
        }
        let proc_list = self.x837_procs_of(&claim_procs)?;
        if med == EnumClaimMedType::Dental && unique_diagnoses(&proc_list, false).0.len() > 4 {
            comma(&mut strb);
            strb += "Claim has more than 4 unique diagnosis codes.  Create multiple claims instead.";
        }
        if unique_diagnoses(&proc_list, true).0.len() > 12 {
            comma(&mut strb);
            strb += "Claim has more than 12 unique diagnosis codes.  Create multiple claims instead.";
        }
        if med == EnumClaimMedType::Dental && claim.is_ortho && claim.ortho_total_m > 0 && claim.ortho_total_m < claim.ortho_remain_m {
            comma(&mut strb);
            strb += "Ortho months total must be greater than or equal to ortho months remaining.";
        }
        let in_process: Vec<ProcMultiVisit> = self.db.select::<ProcMultiVisit>("WHERE IsInProcess=1", ())?;
        let mut lk = lk;
        let mut princ = false;
        let mut zero_fee = false;
        let separate_treat = lk.pref_bool("EclaimsSeparateTreatProv");
        for (idx, cp) in claim_procs.iter().enumerate() {
            let proc = proc_from_list(&proc_list, cp.proc_num);
            let pc = self.x837_proc_code(&mut lk, proc.code_num)?;
            if let Some(pmv) = in_process.iter().find(|x| x.proc_num == proc.proc_num) {
                if pmv.is_in_process && pmv.proc_status == ProcStat::C {
                    strb += &format!("{} is In Process", pc.abbr_desc);
                }
            }
            if cp.fee_billed == 0.0 && cp.status != ClaimProcStatus::Supplemental && !cp.is_overpay {
                zero_fee = true;
            }
            let bad_mod = |m: &str| !m.is_empty() && m.chars().count() != 2;
            if med == EnumClaimMedType::Medical {
                if proc.icd_version != 9 && proc.is_princ_diag && !proc.diagnostic_code.is_empty() {
                    princ = true;
                }
                for (m, n) in [(&proc.code_mod1, 1), (&proc.code_mod2, 2), (&proc.code_mod3, 3), (&proc.code_mod4, 4)] {
                    if bad_mod(m) {
                        comma(&mut strb);
                        strb += &format!("{} mod{n}", pc.abbr_desc);
                    }
                }
                if rx!(r"^[0-9]{3}99\n?\z").is_match(&cp.code_sent) && proc.claim_note.trim().is_empty() {
                    comma(&mut strb);
                    strb += &format!("{} proc e-claim note missing", pc.abbr_desc);
                }
            } else if med == EnumClaimMedType::Institutional {
                if proc.rev_code.is_empty() {
                    comma(&mut strb);
                    strb += &format!("proc{}-RevenueCode", idx + 1);
                }
                for (m, n) in [(&proc.code_mod1, 1), (&proc.code_mod2, 2), (&proc.code_mod3, 3), (&proc.code_mod4, 4)] {
                    if bad_mod(m) {
                        comma(&mut strb);
                        strb += &format!("{} mod{n}", pc.abbr_desc);
                    }
                }
                if !pc.drug_ndc.is_empty() && proc.drug_qty > 0.0 && proc.drug_unit == EnumProcDrugUnit::None {
                    comma(&mut strb);
                    strb += &format!("{} drug unit", pc.abbr_desc);
                }
            } else if med == EnumClaimMedType::Dental {
                if pc.treat_area == TreatmentArea::Arch && proc.surf.is_empty() {
                    comma(&mut strb);
                    strb += &format!("{} missing arch", pc.abbr_desc);
                }
                if (pc.treat_area == TreatmentArea::ToothRange || pc.area_also_tooth_range) && proc.tooth_range.is_empty() {
                    comma(&mut strb);
                    strb += &format!("{} tooth range", pc.abbr_desc);
                }
                if pc.treat_area == TreatmentArea::ToothRange && proc.unit_qty > 1 {
                    comma(&mut strb);
                    strb += &format!("{} unit quantity must be 1 since area is tooth range", pc.abbr_desc);
                }
                if (pc.treat_area == TreatmentArea::Tooth || pc.treat_area == TreatmentArea::Surf) && !crate::chart_entry::is_valid_tooth(&proc.tooth_num) {
                    comma(&mut strb);
                    strb += &format!("{} tooth number", pc.abbr_desc);
                }
                if pc.treat_area == TreatmentArea::Surf && proc.surf.is_empty() {
                    comma(&mut strb);
                    strb += &format!("{} surface missing", pc.abbr_desc);
                }
                if pc.is_prosth {
                    if proc.prosthesis.is_empty() {
                        comma(&mut strb);
                        strb += &format!("procedure {} must indicate prosthesis Initial or Replacement", pc.proc_code);
                    }
                    if proc.prosthesis == "R" && year(proc.date_original_prosth) < 1880 {
                        comma(&mut strb);
                        strb += &format!("procedure {} must indicate prosthesis Original Date", pc.proc_code);
                    }
                }
            }
            let mut prov_treat_proc = treat_prov.clone();
            if claim.prov_treat != proc.prov_num && separate_treat {
                prov_treat_proc = lk.providers.iter().find(|p| p.prov_num == proc.prov_num).cloned().unwrap_or_else(|| first.clone());
                let code = &pc.proc_code;
                if prov_treat_proc.l_name.is_empty() {
                    comma(&mut strb);
                    strb += &format!("Treat Prov LName for proc {code}");
                }
                if prov_treat_proc.f_name.is_empty() && !prov_treat_proc.is_not_person {
                    comma(&mut strb);
                    strb += &format!("Treat Prov FName for proc {code}");
                }
                if prov_treat_proc.national_prov_id.chars().count() < 2 {
                    comma(&mut strb);
                    strb += &format!("Treat Prov NPI for proc {code}");
                }
                if med != EnumClaimMedType::Institutional
                    && !prov_treat_proc.taxonomy_code_override.is_empty()
                    && prov_treat_proc.taxonomy_code_override.chars().count() != 10
                {
                    comma(&mut strb);
                    strb += &format!("Treating Prov Taxonomy Code for proc {code} must be 10 characters");
                }
                if !npi_ok(&prov_treat_proc.national_prov_id) {
                    comma(&mut strb);
                    strb += &format!("Treat Prov NPI for proc {code} must be a 10 digit number with an optional prefix of 80840");
                }
            }
            if med == EnumClaimMedType::Medical {
                if let Some(po) = lk.ordering_prov(&claim, &carrier, &proc, &prov_treat_proc) {
                    if !po.is_not_person && po.prov_num != proc.prov_num && po.prov_num != claim.prov_treat && po.prov_num != claim.prov_bill {
                        let code = &pc.proc_code;
                        if po.l_name.is_empty() {
                            comma(&mut strb);
                            strb += &format!("Ordering prov {} LName for proc {code}", po.abbr);
                        }
                        if po.f_name.is_empty() {
                            comma(&mut strb);
                            strb += &format!("Ordering prov {} FName for proc {code}", po.abbr);
                        }
                        if !npi_ok(&po.national_prov_id) {
                            comma(&mut strb);
                            strb += &format!("Ordering Prov {} NPI for proc {code} must be a 10 digit number with an optional prefix of 80840", po.abbr);
                        }
                    }
                }
            }
            if proc.site_num > 0 {
                let site = lk.sites.iter().find(|x| x.site_num == proc.site_num).cloned().unwrap_or_default();
                if site.prov_num > 0 {
                    let pf = lk.prov(site.prov_num);
                    let code = &pc.proc_code;
                    if pf.l_name.is_empty() {
                        comma(&mut strb);
                        strb += &format!("Site prov {} LName for proc {code}", pf.abbr);
                    }
                    if !npi_ok(&pf.national_prov_id) {
                        comma(&mut strb);
                        strb += &format!("Site prov {} NPI for proc {code} must be a 10 digit number with an optional prefix of 80840", pf.abbr);
                    }
                    if site.address.trim().is_empty() {
                        comma(&mut strb);
                        strb += &format!("Site address for proc {code}");
                    }
                    if site.city.trim().chars().count() < 2 {
                        comma(&mut strb);
                        strb += &format!("Site city for proc {code}");
                    }
                    if site.state.trim().chars().count() != 2 {
                        comma(&mut strb);
                        strb += &format!("Site state for proc {code}");
                    }
                    if !zip_ok(site.zip.trim()) {
                        comma(&mut strb);
                        strb += &format!("Site zip for proc {code}");
                    }
                }
            }
        }
        if med == EnumClaimMedType::Medical && !princ {
            comma(&mut strb);
            strb += "Princ Diagnosis";
        }
        if zero_fee {
            comma1(&mut warning);
            warning += "Claim contains one or more procedures with a $0 fee billed";
        }
        Ok((strb, warning, String::new()))
    }

    /// Patients.ArePatientsClonesOfEachOther.
    fn x837_clones(&mut self, a: i64, b: i64) -> Result<bool> {
        if a == b {
            return Ok(false);
        }
        let from = |s: &mut Session, p: i64| -> Result<Vec<i64>> {
            Ok(s.db.rows("SELECT PatNumTo FROM patientlink WHERE PatNumFrom=? AND LinkType=2", (p,))?.iter().map(|r| r[0].as_i64()).collect())
        };
        let to = |s: &mut Session, p: i64| -> Result<Vec<i64>> {
            Ok(s.db.rows("SELECT PatNumFrom FROM patientlink WHERE PatNumTo=? AND LinkType=2", (p,))?.iter().map(|r| r[0].as_i64()).collect())
        };
        if from(self, a)?.contains(&b) || from(self, b)?.contains(&a) {
            return Ok(true);
        }
        let ta = to(self, a)?;
        let tb = to(self, b)?;
        if !ta.is_empty() && !tb.is_empty() {
            return Ok(ta[0] == tb[0]);
        }
        Ok(false)
    }
}

/// Eclaims.GetNoProceduresOnClaimMessage.
pub const NO_PROCEDURES: &str = "No procedures attached please recreate claim";

fn non_an(s: &str) -> String {
    const VALID: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!\"&'()*+,-./:;?= ";
    upper(s).chars().filter(|c| !VALID.contains(*c)).collect()
}

fn validate_carrier(strb: &mut String, carrier: &Carrier, pre: &str) {
    let comma1 = |b: &mut String| {
        if !b.is_empty() {
            b.push(',');
        }
    };
    if carrier.address.trim().is_empty() {
        comma1(strb);
        *strb += &format!("{pre}Carrier Address");
    }
    if carrier.city.trim().chars().count() < 2 {
        comma1(strb);
        *strb += &format!("{pre}Carrier City");
    }
    if carrier.state.trim().chars().count() != 2 {
        comma1(strb);
        *strb += &format!("{pre}Carrier State(2 char)");
    }
    if !zip_ok(carrier.zip.trim()) {
        comma1(strb);
        *strb += &format!("{pre}Carrier Zip");
    }
}

fn validate_subscriber(strb: &mut String, p: &Patient, label: &str) {
    let comma1 = |b: &mut String| {
        if !b.is_empty() {
            b.push(',');
        }
    };
    if p.address.trim().is_empty() {
        comma1(strb);
        *strb += &format!("{label} Address");
    }
    if p.city.trim().is_empty() {
        comma1(strb);
        *strb += &format!("{label} City");
    }
    if p.state.trim().is_empty() {
        comma1(strb);
        *strb += &format!("{label} State");
    }
    if !zip_ok(p.zip.trim()) {
        comma1(strb);
        *strb += &format!("{label} Zip");
    }
}

/// N3 and N4 segments. state_min is 2 for most addresses and -1 for payers (no padding).
#[allow(clippy::too_many_arguments)]
fn write_address(o: &mut Out, sp: &Sep, a1: &str, a2: &str, city: &str, state: &str, zip: &str, state_min: i32) {
    let s = &sp.s;
    o.w(&format!("N3{s}{}", sp.so(a1, 55)));
    if !a2.is_empty() {
        o.w(&format!("{s}{}", sp.so(a2, 55)));
    }
    o.end(sp);
    o.w(&format!("N4{s}{}{s}{}{s}{}", sp.so(city, 30), sp.so2(state, 2, state_min), sp.so(&zip.replace('-', ""), 15)));
    o.end(sp);
}

fn nm1_prov(o: &mut Out, sp: &Sep, code: &str, p: &Provider) {
    nm1_provider(o, sp, code, &p.f_name, &p.mi, &p.l_name, &p.national_prov_id, p.is_not_person);
}

/// WriteNM1Provider.
#[allow(clippy::too_many_arguments)]
fn nm1_provider(o: &mut Out, sp: &Sep, code: &str, f: &str, m: &str, l: &str, npi: &str, not_person: bool) {
    if l.is_empty() {
        return;
    }
    let s = &sp.s;
    let npi_long = npi.chars().count() > 1;
    o.w(&format!("NM1{s}{code}{s}{}{s}{}", if not_person { "2" } else { "1" }, sp.so(l, 60)));
    if (!f.is_empty() && !not_person) || (!m.is_empty() && !not_person) || npi_long {
        o.w(&format!("{s}{}", if not_person { String::new() } else { sp.so(f, 35) }));
    }
    if (!m.is_empty() && !not_person) || npi_long {
        o.w(&format!("{s}{}", if not_person { String::new() } else { sp.so(m, 25) }));
    }
    if npi_long {
        o.w(&format!("{s}{s}{s}XX{s}{}", sp.so(npi, 80)));
    }
    o.end(sp);
}

/// WriteProv_REFG2orLU.
fn write_ref_g2_lu(o: &mut Out, sp: &Sep, lk: &Lookups, p: &Provider, payor: &str) {
    let mut seg_type = "G2";
    let mut id = String::new();
    if lk.elect_id(payor).is_some_and(|e| e.is_medicaid) {
        id = p.medicaid_id.clone();
    } else {
        let idents = lk.idents(p.prov_num, payor);
        if let Some(first) = idents.first() {
            if first.supp_id_type == ProviderSupplementalID::SiteNumber {
                seg_type = "LU";
            }
            id = first.id_number.clone();
        }
    }
    if !id.is_empty() {
        let s = &sp.s;
        o.w(&format!("REF{s}{seg_type}{s}{}", sp.so(&id, 50)));
        o.end(sp);
    }
}

fn related_causes(sp: &Sep, claim: &Claim) -> String {
    let c = &sp.c;
    match claim.accident_related.as_str() {
        "" => String::new(),
        "A" => format!("AA{c}{c}{c}{}", sp.so2(&claim.accident_st, 2, 2)),
        "E" => "EM".into(),
        _ => "OA".into(),
    }
}

fn dtp_onset(o: &mut Out, sp: &Sep, claim: &Claim, dtp01: &str) {
    let q = claim.date_illness_injury_preg_qualifier.0.to_string();
    if year(claim.date_illness_injury_preg) > 1880 && dtp01 == q {
        let s = &sp.s;
        o.w(&format!("DTP{s}{q}{s}D8{s}{}", ymd(claim.date_illness_injury_preg)));
        o.end(sp);
    }
}

fn dtp_other(o: &mut Out, sp: &Sep, claim: &Claim, dtp01: &str) {
    let q = format!("{:03}", claim.date_other_qualifier);
    if year(claim.date_other) > 1880 && dtp01 == q {
        let s = &sp.s;
        o.w(&format!("DTP{s}{q}{s}D8{s}{}", ymd(claim.date_other)));
        o.end(sp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(net_g(95.0), "95");
        assert_eq!(net_g(95.5), "95.5");
        assert_eq!(net_g(0.1 + 0.2), "0.3");
        assert_eq!(net_fixed(2.675, 2), "2.68");
        assert_eq!(net_fixed(0.005, 2), "0.01");
        assert_eq!(net_fixed(-0.001, 2), "0.00");
        assert_eq!(amount_no_leading(0.5), ".50");
        assert_eq!(amount_no_leading(0.0), ".00");
        assert_eq!(amount_no_leading(12.0), "12.00");
        assert_eq!(dec_f2(dec_units(10.0) + dec_units(60.0) + dec_units(70.0)), "140.00");
        assert_eq!(net_g_f32(1.5), "1.5");
    }

    #[test]
    fn po_box() {
        assert!(has_po_box("P.O. BOX 85118"));
        assert!(has_po_box("PO Box 12"));
        assert!(!has_po_box("125 Satin Heights"));
    }
}
