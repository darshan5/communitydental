//! ERA 835 (X12 health care claim payment/advice), as 24.3 reads it (X12object, X835 and its Hx835 helper classes):
//! the segments, the payer and payee, the claims paid with their procedures and adjustments, provider adjustments,
//! split claims, claims matched to the office's claims (Claims.GetClaimFromX12), whether each claim has been
//! processed and the ERA's status.
mod codes;

use crate::{Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime};
use rust_decimal::{Decimal, RoundingStrategy};
use std::str::FromStr;

use codes::*;

pub const MIN_DATE: NaiveDate = match NaiveDate::from_ymd_opt(1, 1, 1) {
    Some(d) => d,
    None => panic!(),
};

/// decimal.ToString("f2") (.NET Framework rounds half away from zero).
pub fn f2(d: Decimal) -> String {
    format!("{:.2}", d.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero))
}

/// double.ToString("f") with the invariant culture (2 places), as POut.Double writes it.
pub fn f2_double(x: f64) -> String {
    let d = Decimal::from_str(&format!("{x}")).unwrap_or_default();
    f2(d)
}

/// PIn.Decimal: Convert.ToDecimal with the en-US culture; anything it can't read is 0.
pub fn pin_decimal(s: &str) -> Decimal {
    if s.is_empty() {
        return Decimal::ZERO;
    }
    let t = s.trim().replace(',', "");
    if t.is_empty() || t.contains(['e', 'E']) {
        return Decimal::ZERO;
    }
    Decimal::from_str(&t).unwrap_or(Decimal::ZERO)
}

/// PIn.Long / PIn.Int: Convert.ToInt64, which throws on text it can't read.
pub(crate) fn pin_long(s: &str) -> std::result::Result<i64, String> {
    if s.is_empty() {
        return Ok(0);
    }
    let t = s.trim();
    let t = t.strip_prefix('+').unwrap_or(t);
    t.parse::<i64>().map_err(|_| "Input string was not in a correct format.".to_string())
}

/// X12Parse.ToDate: CCYYMMDD; MinValue when short or the year is out of range; throws on bad numbers or dates.
fn to_date(e: &str) -> std::result::Result<NaiveDate, String> {
    if e.chars().count() < 8 {
        return Ok(MIN_DATE);
    }
    let c: Vec<char> = e.chars().collect();
    let year = pin_long(&c[0..4].iter().collect::<String>())?;
    if !(1880..9999).contains(&year) {
        return Ok(MIN_DATE);
    }
    let month = pin_long(&c[4..6].iter().collect::<String>())?;
    let day = pin_long(&c[6..8].iter().collect::<String>())?;
    NaiveDate::from_ymd_opt(year as i32, month as u32, day as u32).ok_or_else(|| "Year, Month, and Day parameters describe an un-representable DateTime.".to_string())
}

/// One segment (X12Segment).
#[derive(Clone, Debug, Default)]
pub struct Seg {
    pub id: String,
    pub el: Vec<String>,
    /// Zero-based index within the whole message.
    pub index: usize,
    sub: char,
}

impl Seg {
    /// The message's subelement separator.
    pub fn sub_sep(&self) -> char {
        self.sub
    }
    pub fn get(&self, i: usize) -> &str {
        self.el.get(i).map_or("", |s| s.as_str())
    }
    /// Get(element, subelement), the subelement 1-based.
    pub fn get_sub(&self, i: usize, sub: usize) -> String {
        let Some(e) = self.el.get(i) else { return String::new() };
        let parts: Vec<&str> = e.split(self.sub).collect();
        if parts.len() < sub {
            return String::new();
        }
        parts[sub - 1].to_string()
    }
}

#[derive(Clone, Debug, Default)]
pub struct X12Trans {
    pub header: Seg,
    pub segs: Option<Vec<Seg>>,
}

#[derive(Clone, Debug, Default)]
pub struct X12Group {
    pub header: Seg,
    pub trans: Option<Vec<X12Trans>>,
}

/// An X12 message (X12object).
#[derive(Clone, Debug, Default)]
pub struct X12 {
    pub sub: char,
    pub seg_sep: char,
    pub segs: Vec<Seg>,
    pub groups: Vec<X12Group>,
}

impl X12 {
    /// X12object(messageText). Errors where 24.3's constructor throws.
    pub fn parse(text: &str) -> std::result::Result<X12, String> {
        let t: String = text.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        if !t.starts_with("ISA") {
            return Err("ISA not found".into());
        }
        let c: Vec<char> = t.chars().collect();
        if c.len() < 106 {
            return Err("Index and length must refer to a location within the string.".into());
        }
        let (elem, sub, seg_sep) = (c[3], c[104], c[105]);
        let mut x = X12 { sub, seg_sep, ..Default::default() };
        for (i, raw) in t.split(seg_sep).enumerate() {
            let el: Vec<String> = raw.split(elem).map(|s| s.to_string()).collect();
            let seg = Seg { id: el[0].clone(), el, index: i, sub };
            x.segs.push(seg.clone());
            if raw.is_empty() {
                continue;
            }
            match seg.id.as_str() {
                "ISA" | "IEA" | "GE" | "SE" | "TA1" => {}
                "GS" => x.groups.push(X12Group { header: seg, trans: None }),
                "ST" => {
                    let g = x.groups.last_mut().ok_or("Index was out of range.")?;
                    g.trans.get_or_insert_with(Vec::new).push(X12Trans { header: seg, segs: None });
                }
                _ => {
                    let g = x.groups.last_mut().ok_or("Index was out of range.")?;
                    let tr = g.trans.as_mut().ok_or("Object reference not set to an instance of an object.")?;
                    let tr = tr.last_mut().ok_or("Index was out of range.")?;
                    tr.segs.get_or_insert_with(Vec::new).push(seg);
                }
            }
        }
        Ok(x)
    }

    /// X12object.ToX12object: None when not X12 or unreadable.
    pub fn to_x12(text: &str) -> Option<X12> {
        if text.encode_utf16().count() < 106 || !text.starts_with("ISA") {
            return None;
        }
        X12::parse(text).ok()
    }

    pub fn tran_set_ids(&self) -> Vec<String> {
        self.groups.first().and_then(|g| g.trans.as_ref()).map_or(vec![], |t| t.iter().map(|t| t.header.get(2).to_string()).collect())
    }

    pub fn is_835(&self) -> bool {
        self.groups.len() == 1 && self.groups[0].header.get(1) == "HP"
    }
    pub fn is_ack_interchange(&self) -> bool {
        self.segs.iter().any(|s| s.id == "TA1") && self.groups.is_empty()
    }
    pub fn is_997(&self) -> bool {
        self.groups.len() == 1 && self.groups[0].header.get(1) == "FA" && self.groups[0].trans.as_ref().is_some_and(|t| t.first().is_some_and(|t| t.header.get(1) == "997"))
    }
    pub fn is_999(&self) -> bool {
        self.groups.len() == 1 && self.groups[0].header.get(1) == "FA" && self.groups[0].trans.as_ref().is_some_and(|t| t.first().is_some_and(|t| t.header.get(1) == "999"))
    }
}

/// CAS adjustment (Hx835_Adj).
#[derive(Clone, Debug, Default)]
pub struct Adj {
    pub adjust_remarks: String,
    pub reason_descript: String,
    pub adj_amt: Decimal,
    pub adj_code: String,
    pub is_deductible: bool,
    pub reason_code: String,
}

/// Hx835_Info.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub field_name: String,
    pub field_value: String,
    pub field_value_raw: String,
    pub is_remark_code: bool,
}

/// Hx835_Name.
#[derive(Clone, Debug, Default)]
pub struct Name {
    pub fname: String,
    pub mname: String,
    pub lname: String,
    pub suffix: String,
    pub subscriber_id: String,
    pub subscriber_id_type_desc: String,
}

impl Name {
    pub fn to_string_id(&self, with_id: bool) -> String {
        let mut name = self.fname.clone();
        for part in [&self.mname, &self.lname, &self.suffix] {
            if !part.is_empty() {
                if !name.is_empty() {
                    name.push(' ');
                }
                name += part;
            }
        }
        if with_id && !self.subscriber_id.is_empty() {
            if !name.is_empty() {
                name += " - ";
            }
            name += &format!("{}: {}", self.subscriber_id_type_desc, self.subscriber_id);
        }
        name
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.to_string_id(true))
    }
}

/// PLB provider adjustment (Hx835_ProvAdj).
#[derive(Clone, Debug, Default)]
pub struct ProvAdj {
    pub npi: String,
    pub date_fiscal_period: NaiveDate,
    pub reason_code_descript: String,
    pub reason_code: String,
    pub ref_identification: String,
    pub adj_amt: Decimal,
}

/// A procedure paid (Hx835_Proc).
#[derive(Clone, Debug, Default)]
pub struct EraProc {
    pub segment_count: usize,
    pub proc_code_adjudicated: String,
    pub proc_fee: Decimal,
    pub ins_paid: Decimal,
    pub pre_auth_ins_est: Decimal,
    pub proc_code_billed: String,
    pub date_service_start: NaiveDate,
    pub date_service_end: NaiveDate,
    pub proc_num: i64,
    pub adjustments: Vec<Adj>,
    pub supplemental_info: Vec<Info>,
    /// (code, text).
    pub remarks: Vec<(String, String)>,
    pub pat_resp_total: Decimal,
    pub patient_portion_amt: Decimal,
    pub deductible_amt: Decimal,
    pub writeoff_amt: Decimal,
    pub allowed_amt: Decimal,
    pub plan_ordinal: i64,
    pub plan_num: i64,
    pub partial_plan_num: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchingFormat {
    LineNumber,
    P,
    X,
    Y,
}

impl EraProc {
    pub fn matching_version(&self) -> MatchingFormat {
        if self.proc_num != 0 && self.plan_ordinal != 0 && self.plan_num != 0 {
            MatchingFormat::X
        } else if self.proc_num != 0 && self.plan_ordinal != 0 && self.partial_plan_num != 0 {
            MatchingFormat::Y
        } else if self.proc_num != 0 {
            MatchingFormat::P
        } else {
            MatchingFormat::LineNumber
        }
    }

    /// GetRemarks: the adjustments, then the remark codes.
    pub fn get_remarks(&self) -> String {
        let mut s = String::new();
        for (i, a) in self.adjustments.iter().enumerate() {
            if i > 0 {
                s += "\r\n";
            }
            s += &format!("{} - {}", a.adjust_remarks, a.reason_descript);
        }
        for r in &self.remarks {
            if !s.is_empty() {
                s += "\r\n";
            }
            s += &r.1;
        }
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EraClaimStatus {
    NotMatched,
    ManuallyDetached,
    Attached,
}

/// A claim paid (Hx835_Claim).
#[derive(Clone, Debug, Default)]
pub struct EraClaim {
    pub clp_segment_index: usize,
    pub segment_count: usize,
    pub npi: String,
    pub claim_tracking_number: String,
    pub payer_control_number: String,
    pub code_clp02: String,
    pub status_code_descript: String,
    pub claim_fee: Decimal,
    pub ins_paid: Decimal,
    pub pre_auth_ins_est: Decimal,
    pub patient_resp_amt: Decimal,
    pub patient_portion_amt: Decimal,
    pub patient_deduct_amt: Decimal,
    pub writeoff_amt: Decimal,
    pub patient_name: Name,
    pub subscriber_name: Name,
    pub date_service_start: NaiveDate,
    pub date_service_end: NaiveDate,
    pub date_payer_received: NaiveDate,
    pub claim_adjustments: Vec<Adj>,
    pub adjudication_info: Vec<Info>,
    pub supplemental_info: Vec<Info>,
    pub procs: Vec<EraProc>,
    pub claim_adjustment_total: Decimal,
    pub allowed_amt: Decimal,
    pub is_split_claim: bool,
    pub claim_num: i64,
    pub is_attached_to_claim: bool,
    pub date_received: NaiveDate,
    pub is_preauth: bool,
    pub is_reversal: bool,
    /// Indexes of the other claims of a split claim.
    pub other_split_claims: Vec<usize>,
}

impl EraClaim {
    pub fn claim_status(&self) -> EraClaimStatus {
        if self.is_attached_to_claim && self.claim_num == 0 {
            EraClaimStatus::ManuallyDetached
        } else if self.claim_num != 0 {
            EraClaimStatus::Attached
        } else {
            EraClaimStatus::NotMatched
        }
    }

    /// GetRemarks: the claim adjustments.
    pub fn get_remarks(&self) -> String {
        self.claim_adjustments.iter().map(|a| format!("{} - {}", a.adjust_remarks, a.reason_descript)).collect::<Vec<_>>().join("\r\n")
    }

    /// DoesPatientNameMatch.
    pub fn does_patient_name_match(&self, fname: &str, lname: &str) -> bool {
        let pf = fname.trim().to_lowercase();
        let pl = lname.trim().to_lowercase();
        let cf = self.patient_name.fname.trim().to_lowercase();
        let cl = self.patient_name.lname.trim().to_lowercase();
        pl == cl && (pf == cf || (pf.chars().count() > 1 && cf.starts_with(&pf)))
    }
}

/// One EOB of an 835 (X835).
#[derive(Clone, Debug, Default)]
pub struct Era {
    /// The etrans it came from.
    pub etrans_num: i64,
    pub etrans_date_time: NaiveDateTime,
    pub control_id: String,
    pub transaction_handling_descript: String,
    pub ins_paid: Decimal,
    pub is_credit: bool,
    pub payment_method_code: String,
    pub pay_method_descript: String,
    pub account_num_receiving: String,
    pub date_effective: NaiveDate,
    pub trans_ref_num: String,
    pub payer_name: String,
    pub payer_id: String,
    pub payer_address: String,
    pub payer_city: String,
    pub payer_state: String,
    pub payer_zip: String,
    pub payer_contact_bl: String,
    pub payer_contact_cx: String,
    pub payer_contact_ic: String,
    pub payee_name: String,
    pub payee_id_type: String,
    pub payee_id: String,
    pub claims: Vec<EraClaim>,
    pub prov_adjs: Vec<ProvAdj>,
}

fn amount_qualifier(code: &str) -> String {
    match code {
        "AU" => "Coverage Amount",
        "B6" => "Allowed - Actual",
        "D8" => "Discount Amount",
        "DY" => "Per Day Limit",
        "F5" => "Patient Amount Paid",
        "I" => "Interest",
        "KH" => "Late Filing Reduction",
        "NL" => "Negative Ledger Balance",
        "T" => "Tax",
        "T2" => "Total Claim Before Taxes",
        "ZK" => "Federal Medicare or Medicaid Payment Mandate - Category 1",
        "ZL" => "Federal Medicare or Medicaid Payment Mandate - Category 2",
        "ZM" => "Federal Medicare or Medicaid Payment Mandate - Category 3",
        "ZN" => "Federal Medicare or Medicaid Payment Mandate - Category 4",
        "ZO" => "Federal Medicare or Medicaid Payment Mandate - Category 5",
        _ => return format!("Qualifier Code: {code}"),
    }
    .into()
}

pub fn claim_status_code(code: &str) -> &'static str {
    match code {
        "1" => "Processed as Primary",
        "2" => "Processed as Secondary",
        "3" => "Processed as Tertiary",
        "4" => "Denied",
        "19" => "Processed as Primary, Forwarded to Additional Payer(s)",
        "20" => "Processed as Secondary, Forwarded to Additional Payer(s)",
        "21" => "Processed as Tertiary, Forwarded to Additional Payer(s)",
        "22" => "Reversal of Previous Payment",
        "23" => "Not Our Claim, Forwarded to Additional Payer(s)",
        "25" => "Predetermination Pricing Only - No Payment",
        _ => "",
    }
}

pub fn payment_method_descript(code: &str) -> String {
    match code {
        "ACH" => "Automated Clearing House (ACH)",
        "BOP" => "Financial Institution Option",
        "CHK" => "Check",
        "FWT" => "Federal Reserve Funds/Wire Transfer - Nonrepetitive",
        "NON" => "Non-payment Data",
        _ => return format!("Pay Method Code: {code}"),
    }
    .into()
}

fn prov_adj_code(code: &str) -> String {
    match code {
        "50" => "Late Charge",
        "51" => "Interest Penalty Charge",
        "72" => "Authorized Return",
        "90" => "Early Payment Allowance",
        "AH" => "Origination Fee",
        "AM" => "Applied to Borrower's Account",
        "AP" => "Acceleration of Benefits",
        "B2" => "Rebate",
        "B3" => "Recovery Allowance",
        "BD" => "Bad Debt Adjustment",
        "BN" => "Bonus",
        "C5" => "Temporary Allowance",
        "CR" => "Capitation Interest",
        "CS" => "Adjustment",
        "CT" => "Capitation Payment",
        "CV" => "Capital Passthru",
        "CW" => "Certified Registered Nurse Anesthetist Passthru",
        "DM" => "Direct Medical Education Passthru",
        "E3" => "Withholding",
        "FB" => "Forwarding Balance",
        "FC" => "Fund Allocation",
        "GO" => "Graduate Medical Education Passthru",
        "HM" => "Hemophilia Clotting Factor Supplement",
        "IP" => "Incentive Premium Payment",
        "IR" => "Internal Revenue Service Withholding",
        "IS" => "Interim Settlement",
        "J1" => "Nonreimbursable",
        "L3" => "Penalty",
        "L6" => "Interest Owed",
        "LE" => "Levy",
        "LS" => "Lump Sum",
        "OA" => "Organ Acquisition Passthru",
        "OB" => "Offset for Affiliated Providers",
        "PI" => "Periodic Interim Payment",
        "PL" => "Payment Final",
        "RA" => "Retro-activity Adjustment",
        "RE" => "Return on Equity",
        "SL" => "Student Loan Repayment",
        "TL" => "Third Party Liability",
        "WO" => "Overpayment Recovery",
        "WU" => "Unspecified Recovery",
        _ => return format!("Reason {code}"),
    }
    .into()
}

fn transaction_handling(code: &str) -> String {
    match code {
        "C" => "Payment Accompanies Remittance Advice",
        "D" => "Make Payment Only",
        "H" => "Notification Only",
        "I" => "Remittance Information Only",
        "P" => "Prenotification of Future Transfers",
        "U" => "Split Payment and Remittance",
        "X" => "Handling Party's Option to Split Payment and Remittance",
        _ => return format!("Transaction Code: {code}"),
    }
    .into()
}

fn adj_code_descript(code: &str) -> &'static str {
    match code {
        "CO" => "Contractual Obligations",
        "PI" => "Payor Initiated Reductions",
        "PR" => "Patient Responsibility",
        _ => "Other Adjustments",
    }
}

fn clp02_equivalent(a: &str, b: &str) -> bool {
    let set: &[&str] = match a {
        "1" | "19" => &["1", "19"],
        "2" | "20" => &["2", "20"],
        "3" | "21" => &["3", "21"],
        "4" => &["4"],
        "22" => &["22"],
        "23" => &["23"],
        "25" => &["25"],
        _ => return false,
    };
    set.contains(&b)
}

type R<T> = std::result::Result<T, String>;

struct Parser<'a> {
    s: &'a [Seg],
    sub: char,
    era: Era,
    today: NaiveDate,
}

impl<'a> Parser<'a> {
    fn seg(&self, i: usize) -> R<&'a Seg> {
        self.s.get(i).ok_or_else(|| "Index was out of range. Must be non-negative and less than the size of the collection.".to_string())
    }
    fn is(&self, i: usize, id: &str) -> bool {
        i < self.s.len() && self.s[i].id == id
    }
    fn is1(&self, i: usize, id: &str, e1: &str) -> bool {
        self.is(i, id) && self.s[i].get(1) == e1
    }

    fn date_received(&self) -> NaiveDate {
        let e = &self.era;
        match e.payment_method_code.as_str() {
            "ACH" | "BOP" | "FWT" if e.date_effective.year() > 1980 => e.date_effective,
            _ => self.today,
        }
    }

    fn run(&mut self) -> R<()> {
        let b = self.seg(0)?;
        self.era.transaction_handling_descript = transaction_handling(b.get(1));
        self.era.ins_paid = pin_decimal(b.get(2));
        self.era.is_credit = b.get(3) == "C";
        self.era.payment_method_code = b.get(4).to_string();
        self.era.pay_method_descript = payment_method_descript(b.get(4));
        let mut acct = b.get(15).to_string();
        let n = acct.encode_utf16().count();
        if n > 4 {
            acct = acct.chars().skip(acct.chars().count() - 4).collect();
        }
        self.era.account_num_receiving = acct;
        self.era.date_effective = to_date(b.get(16))?;
        self.era.trans_ref_num = self.seg(1)?.get(2).to_string();
        let mut i = 2;
        if self.is(i, "CUR") {
            i += 1;
        }
        if self.is1(i, "REF", "EV") {
            i += 1;
        }
        if self.is1(i, "REF", "F2") {
            i += 1;
        }
        if self.is(i, "DTM") {
            i += 1;
        }
        let n1 = self.seg(i)?;
        self.era.payer_name = n1.get(2).to_string();
        self.era.payer_id = n1.get(4).to_string();
        i += 1;
        let n3 = self.seg(i)?;
        self.era.payer_address = if n3.get(2).is_empty() { n3.get(1).to_string() } else { format!("{} {}", n3.get(1), n3.get(2)) };
        i += 1;
        let n4 = self.seg(i)?;
        self.era.payer_city = n4.get(1).to_string();
        self.era.payer_state = n4.get(2).to_string();
        self.era.payer_zip = n4.get(3).to_string();
        i += 1;
        while self.is(i, "REF") {
            i += 1;
        }
        while self.is(i, "PER") {
            let s = &self.s[i];
            let info = per(s);
            match s.get(1) {
                "CX" => self.era.payer_contact_cx = info,
                "BL" => self.era.payer_contact_bl = info,
                "IC" => self.era.payer_contact_ic = info,
                _ => {}
            }
            i += 1;
        }
        if self.is1(i, "N1", "PE") {
            let s = &self.s[i];
            self.era.payee_name = s.get(2).to_string();
            self.era.payee_id_type = match s.get(3) {
                "FI" => "TIN",
                "XV" => "Medicaid ID",
                "XX" => "NPI",
                _ => "",
            }
            .into();
            self.era.payee_id = s.get(4).to_string();
            i += 1;
        }
        if self.is(i, "N3") {
            i += 1;
        }
        if self.is(i, "N4") {
            i += 1;
        }
        while self.is(i, "REF") {
            i += 1;
        }
        if self.is(i, "RDM") {
            i += 1;
        }
        let mut more = true;
        while more {
            more = false;
            if self.is(i, "LX") {
                more = true;
                i += 1;
            }
            let mut npi = String::new();
            if self.is(i, "TS3") {
                more = true;
                npi = self.s[i].get(1).to_string();
                i += 1;
            }
            if self.is(i, "TS2") {
                more = true;
                i += 1;
            }
            if self.is(i, "CLP") {
                more = true;
                let c = self.clp(i, &npi)?;
                i += c.segment_count;
                self.era.claims.push(c);
            }
        }
        while self.is(i, "PLB") {
            let adjs = self.plb(i);
            self.era.prov_adjs.extend(adjs);
            i += 1;
        }
        Ok(())
    }

    fn cas(&self, i: usize) -> Vec<Adj> {
        let s = &self.s[i];
        let code = s.get(1);
        let descript = adj_code_descript(code);
        let mut out = vec![];
        let mut k = 2;
        while k <= 17 {
            let reason = s.get(k);
            let amt = s.get(k + 1);
            k += 3;
            if reason.is_empty() && amt.is_empty() {
                continue;
            }
            let mut a = Adj { adj_code: code.into(), adjust_remarks: descript.into(), adj_amt: pin_decimal(amt), ..Default::default() };
            if a.adj_amt.is_zero() {
                continue;
            }
            if !reason.is_empty() {
                a.reason_descript = desc_139(reason);
                a.reason_code = reason.into();
            }
            if code == "PR" && reason == "1" {
                a.is_deductible = true;
            } else if code != "PR" && reason == "45" {
                a.adj_code = "CO".into();
                a.adjust_remarks = adj_code_descript("CO").into();
            }
            out.push(a);
        }
        out
    }

    fn amt(&self, i: usize) -> Info {
        let s = &self.s[i];
        Info { field_name: amount_qualifier(s.get(1)), field_value: f2(pin_decimal(s.get(2))), ..Default::default() }
    }

    fn name(&self, i: usize) -> Name {
        let s = &self.s[i];
        Name {
            fname: s.get(4).into(),
            mname: s.get(5).into(),
            lname: s.get(3).into(),
            suffix: s.get(7).into(),
            subscriber_id: s.get(9).into(),
            subscriber_id_type_desc: s.get(8).into(),
        }
    }

    fn clp(&self, start: usize, npi: &str) -> R<EraClaim> {
        let s = &self.s[start];
        let clp02 = s.get(2).to_string();
        let mut c = EraClaim {
            clp_segment_index: s.index,
            npi: npi.into(),
            claim_tracking_number: s.get(1).into(),
            payer_control_number: s.get(7).into(),
            is_preauth: clp02 == "25",
            is_reversal: clp02 == "22",
            status_code_descript: claim_status_code(&clp02).into(),
            code_clp02: clp02,
            claim_fee: pin_decimal(s.get(3)),
            ins_paid: pin_decimal(s.get(4)),
            patient_resp_amt: pin_decimal(s.get(5)),
            date_received: self.date_received(),
            ..Default::default()
        };
        let mut i = start + 1;
        while self.is(i, "CAS") {
            c.claim_adjustments.extend(self.cas(i));
            i += 1;
        }
        c.patient_name = Name { fname: "UNKNOWN".into(), lname: "UNKNOWN".into(), ..Default::default() };
        if self.is1(i, "NM1", "QC") {
            c.patient_name = self.name(i);
            i += 1;
        }
        c.subscriber_name = c.patient_name.clone();
        if self.is1(i, "NM1", "IL") {
            c.subscriber_name = self.name(i);
            i += 1;
        }
        for q in ["74", "82", "TT", "PR", "GB"] {
            if self.is1(i, "NM1", q) {
                i += 1;
            }
        }
        if self.is(i, "MIA") {
            c.adjudication_info.extend(self.mia(i));
            i += 1;
        }
        if self.is(i, "MOA") {
            c.adjudication_info.extend(self.moa(i));
            i += 1;
        }
        c.is_split_claim = c.adjudication_info.iter().any(|x| x.is_remark_code && x.field_value_raw == "MA15");
        while self.is(i, "REF") {
            i += 1;
        }
        c.date_service_start = MIN_DATE;
        c.date_service_end = MIN_DATE;
        while self.is(i, "DTM") && matches!(self.s[i].get(1), "050" | "232" | "233") {
            let d = &self.s[i];
            if d.get(2) == "00000000" {
            } else if d.get(1) == "232" {
                c.date_service_start = to_date(d.get(2))?;
            } else if d.get(1) == "233" {
                c.date_service_end = to_date(d.get(2))?;
            }
            i += 1;
        }
        if c.date_service_start != MIN_DATE && c.date_service_end == MIN_DATE {
            c.date_service_end = c.date_service_start;
        } else if c.date_service_start == MIN_DATE && c.date_service_end != MIN_DATE {
            c.date_service_start = c.date_service_end;
        }
        while self.is1(i, "DTM", "036") {
            i += 1;
        }
        c.date_payer_received = MIN_DATE;
        while self.is1(i, "DTM", "050") {
            c.date_payer_received = to_date(self.s[i].get(2))?;
            i += 1;
        }
        while self.is(i, "PER") {
            i += 1;
        }
        while self.is(i, "AMT") {
            c.supplemental_info.push(self.amt(i));
            i += 1;
        }
        while self.is(i, "QTY") {
            i += 1;
        }
        while self.is(i, "SVC") {
            let p = self.svc(i, c.date_service_start, c.date_service_end)?;
            i += p.segment_count;
            c.procs.push(p);
        }
        let mut valid = true;
        for p in &c.procs {
            if c.procs.iter().any(|x| x.proc_num == p.proc_num && x.proc_code_billed != p.proc_code_billed) {
                valid = false;
                break;
            }
            if c.procs.iter().any(|x| x.plan_ordinal == p.plan_ordinal && (x.plan_num != p.plan_num || x.partial_plan_num != p.partial_plan_num)) {
                valid = false;
                break;
            }
        }
        if !valid {
            for p in &mut c.procs {
                p.proc_num = 0;
                p.plan_ordinal = 0;
                p.partial_plan_num = 0;
                p.plan_num = 0;
            }
        }
        for a in &c.claim_adjustments {
            match a.adj_code.as_str() {
                "CO" => c.writeoff_amt += a.adj_amt,
                "PR" if a.is_deductible => c.patient_deduct_amt += a.adj_amt,
                "PR" => c.patient_portion_amt += a.adj_amt,
                _ => {}
            }
        }
        for p in &c.procs {
            c.patient_deduct_amt += p.deductible_amt;
            c.patient_portion_amt += p.patient_portion_amt;
            c.writeoff_amt += p.writeoff_amt;
            c.pre_auth_ins_est += p.pre_auth_ins_est;
        }
        for p in &c.procs {
            if c.date_service_start.year() < 1880 {
                c.date_service_start = p.date_service_start;
            } else if p.date_service_start.year() > 1880 && p.date_service_start < c.date_service_start {
                c.date_service_start = p.date_service_start;
            }
            if c.date_service_end.year() < 1880 {
                c.date_service_end = p.date_service_end;
            } else if p.date_service_end.year() > 1880 && p.date_service_end > c.date_service_end {
                c.date_service_end = p.date_service_end;
            }
        }
        c.segment_count = i - start;
        c.allowed_amt = c.ins_paid + c.pre_auth_ins_est + c.patient_resp_amt;
        Ok(c)
    }

    fn svc(&self, start: usize, claim_start: NaiveDate, claim_end: NaiveDate) -> R<EraProc> {
        let s = &self.s[start];
        let sub_of = |e: &str| -> R<String> {
            let parts: Vec<&str> = e.split(self.sub).collect();
            parts.get(1).map(|x| x.to_string()).ok_or_else(|| "Index was outside the bounds of the array.".to_string())
        };
        let mut p = EraProc { proc_code_adjudicated: sub_of(s.get(1))?, proc_fee: pin_decimal(s.get(2)), ins_paid: pin_decimal(s.get(3)), ..Default::default() };
        p.proc_code_billed = if s.get(6).is_empty() { p.proc_code_adjudicated.clone() } else { sub_of(s.get(6))? };
        let mut i = start + 1;
        p.date_service_start = claim_start;
        p.date_service_end = claim_end;
        while self.is(i, "DTM") {
            let mut d = self.s[i].get(2).to_string();
            if d == "00000000" {
                d = "00010101".into();
            }
            if self.s[i].get(1) == "151" {
                p.date_service_end = to_date(&d)?;
            } else {
                p.date_service_start = to_date(&d)?;
            }
            i += 1;
        }
        if p.date_service_start != MIN_DATE && p.date_service_end == MIN_DATE {
            p.date_service_end = p.date_service_start;
        } else if p.date_service_start == MIN_DATE && p.date_service_end != MIN_DATE {
            p.date_service_start = p.date_service_end;
        }
        while self.is(i, "CAS") {
            p.adjustments.extend(self.cas(i));
            i += 1;
        }
        for a in &p.adjustments {
            match a.adj_code.as_str() {
                "CO" => p.writeoff_amt += a.adj_amt,
                "OA" if a.reason_code == "101" => p.pre_auth_ins_est += a.adj_amt,
                "PR" => {
                    p.pat_resp_total += a.adj_amt;
                    if a.is_deductible {
                        p.deductible_amt += a.adj_amt;
                    } else {
                        p.patient_portion_amt += a.adj_amt;
                    }
                }
                _ => {}
            }
        }
        while self.is(i, "REF") {
            if self.s[i].get(1) == "6R" {
                let r = self.s[i].get(2).to_lowercase();
                let after_first = |x: &str| -> String { x.chars().skip(1).collect() };
                if r.starts_with('y') {
                    let f: Vec<&str> = r.split('/').collect();
                    if f.len() == 3 {
                        p.proc_num = pin_long(&after_first(f[0]))?;
                        p.plan_ordinal = pin_long(f[1])?;
                        p.partial_plan_num = pin_long(f[2])?;
                    }
                }
                if r.starts_with('x') {
                    let f: Vec<&str> = r.split('/').collect();
                    if f.len() == 3 {
                        p.proc_num = pin_long(&after_first(f[0]))?;
                        p.plan_ordinal = pin_long(f[1])?;
                        p.plan_num = pin_long(f[2])?;
                    }
                } else if r.starts_with('p') {
                    p.proc_num = pin_long(&after_first(&r))?;
                }
            }
            i += 1;
        }
        while self.is(i, "AMT") {
            p.supplemental_info.push(self.amt(i));
            i += 1;
        }
        while self.is(i, "QTY") {
            i += 1;
        }
        while self.is(i, "LQ") {
            let l = &self.s[i];
            let code = l.get(2).to_string();
            let remark = match l.get(1) {
                "HE" => desc_411(&code),
                "RX" => format!("Rx Rejection Reason Code: {code}"),
                q => format!("Code List Qualifier: {q} Code: {code}"),
            };
            p.remarks.push((code, remark));
            i += 1;
        }
        p.segment_count = i - start;
        p.allowed_amt = p.ins_paid + p.pre_auth_ins_est + p.pat_resp_total;
        Ok(p)
    }

    fn plb(&self, i: usize) -> Vec<ProvAdj> {
        let s = &self.s[i];
        let npi = s.get(1).to_string();
        let ds = s.get(2);
        let fiscal = (|| {
            let c: Vec<char> = ds.chars().collect();
            if c.len() < 8 {
                return None;
            }
            let y: i32 = c[0..4].iter().collect::<String>().trim().parse().ok()?;
            let m: u32 = c[4..6].iter().collect::<String>().trim().parse().ok()?;
            let d: u32 = c[6..8].iter().collect::<String>().trim().parse().ok()?;
            NaiveDate::from_ymd_opt(y, m, d)
        })()
        .unwrap_or(MIN_DATE);
        let mut out = vec![];
        let mut k = 3;
        while k < s.el.len() {
            let reason = s.get_sub(k, 1);
            let mut a = ProvAdj { npi: npi.clone(), date_fiscal_period: fiscal, reason_code_descript: prov_adj_code(&reason), ..Default::default() };
            if s.get(3).encode_utf16().count() > reason.encode_utf16().count() {
                a.ref_identification = s.get_sub(3, 2);
            }
            a.reason_code = reason;
            a.adj_amt = pin_decimal(s.get(k + 1));
            out.push(a);
            k += 2;
        }
        out
    }

    fn mia(&self, i: usize) -> Vec<Info> {
        let s = &self.s[i];
        let mut out = vec![];
        for k in 1..=24 {
            let v = s.get(k);
            if v.is_empty() {
                continue;
            }
            let money = |n: &str| (n.to_string(), f2(pin_decimal(v)), false);
            let (name, value, remark) = match k {
                1 => ("Covered Days or Visits Count".to_string(), v.to_string(), false),
                2 => money("PPS Operating Outlier Amount"),
                3 => ("Lifetime Psychiatric Days Count".to_string(), v.to_string(), false),
                4 => money("Claim Diagnosis Related Group Amount"),
                5 | 20 | 21 | 22 | 23 => ("Claim Payment Remark".to_string(), desc_411(v), true),
                6 => money("Disproportionate Share Amount"),
                7 => money("Medicare Secondary Payer (MSP) Pass-Through Amount"),
                8 => money("Prospective Payment System (PPS) Capital Amount"),
                9 => money("Prospectice Payment System (PPS) Capital, Federal Specific Portion, Diagnosis Related Group (DRG) Amount"),
                10 => money("Prospective Payment System (PPS) Capital, Hospital Specific Portion, Diagnosis Related Group (DRG) Amount"),
                11 => money("Prospective Payment System (PPS) Capital, Disproportionate Share, Hospital Diagnosis Related Group (DRG) Amount"),
                12 => money("Old Capital Amount"),
                13 => money("Prospective Payment System (PPS) Capital Indirect Medical Education Claim Amount"),
                14 => money("Hospital Specific Diagnosis Related Group (DRG) Amount"),
                15 => ("Cost Report Day Count".to_string(), v.to_string(), false),
                16 => money("Federal Specific Diagnosis Related Group (DRG) Amount"),
                17 => money("Prospective Payment System (PPS) Capital Outlier Amount"),
                18 => money("Indirect Teaching Amount"),
                19 => money("Professional Component Amount Billed But Not Payable"),
                _ => money("Prospective Payment System (PPS) Capital Exception Amount"),
            };
            out.push(Info { field_name: name, field_value: value, field_value_raw: v.into(), is_remark_code: remark });
        }
        out
    }

    fn moa(&self, i: usize) -> Vec<Info> {
        let s = &self.s[i];
        let mut out = vec![];
        for k in 1..=9 {
            let v = s.get(k);
            if v.is_empty() {
                continue;
            }
            let (name, value, remark) = match k {
                1 => ("Reimbursement Rate".to_string(), format!("{}%", pin_decimal(v) * Decimal::from(100)), false),
                2 => ("Claim Health Care Financing Administration Common Procedural Coding System (HCPCS) Payable Amount".to_string(), f2(pin_decimal(v)), false),
                3..=7 => ("Claim Payment Remark".to_string(), desc_411(v), true),
                8 => ("End Stage Renal Disease (ESRD) Payment Amount".to_string(), f2(pin_decimal(v)), false),
                _ => ("Professional Component Amount Billed But Not Payable".to_string(), f2(pin_decimal(v)), false),
            };
            out.push(Info { field_name: name, field_value: value, field_value_raw: v.into(), is_remark_code: remark });
        }
        out
    }
}

fn per(s: &Seg) -> String {
    let mut c = s.get(4).to_string();
    if !s.get(6).is_empty() {
        if !c.is_empty() {
            c += " or ";
        }
        c += s.get(6);
    }
    if !s.get(8).is_empty() {
        if !c.is_empty() {
            c += " x";
        }
        c += s.get(8);
    }
    c
}

impl Era {
    /// new X835(etrans, messageText, tranSetId) up to (not including) the attaches and claim matching:
    /// ProcessMessage and DiscoverSplitClaims. Errors where 24.3 throws.
    pub fn parse(x: &X12, tran_set_id: &str, etrans_num: i64, etrans_date_time: NaiveDateTime, today: NaiveDate) -> std::result::Result<Era, String> {
        let nre = || "Object reference not set to an instance of an object.".to_string();
        let g = x.groups.first().ok_or("Index was out of range. Must be non-negative and less than the size of the collection.")?;
        let trans = g.trans.as_ref().ok_or_else(nre)?;
        let first = trans.first().ok_or("Index was out of range. Must be non-negative and less than the size of the collection.")?;
        let mut control_id = first.header.get(2).to_string();
        let mut segs = first.segs.as_ref();
        for t in trans.iter().skip(1) {
            if tran_set_id == t.header.get(2) {
                control_id = tran_set_id.to_string();
                segs = t.segs.as_ref();
                break;
            }
        }
        let segs = segs.ok_or_else(nre)?;
        let mut p = Parser { s: segs, sub: x.sub, era: Era { etrans_num, etrans_date_time, control_id, ..Default::default() }, today };
        p.run()?;
        let mut era = p.era;
        era.discover_split_claims();
        Ok(era)
    }

    fn discover_split_claims(&mut self) {
        for k in 0..self.claims.len() {
            self.claims[k].other_split_claims.clear();
            self.claims[k].is_split_claim = false;
            let c = &self.claims[k];
            if c.is_reversal {
                continue;
            }
            let mut others: Vec<usize> = (0..self.claims.len())
                .filter(|&j| {
                    let x = &self.claims[j];
                    j != k
                        && x.claim_tracking_number != "0"
                        && !x.claim_tracking_number.is_empty()
                        && x.claim_tracking_number == c.claim_tracking_number
                        && x.patient_name.fname == c.patient_name.fname
                        && x.patient_name.lname == c.patient_name.lname
                })
                .collect();
            let has_reversal = others.iter().any(|&j| self.claims[j].is_reversal);
            others.retain(|&j| !(self.claims[j].is_reversal && !clp02_equivalent(&self.claims[j].code_clp02, &c.code_clp02)));
            if has_reversal && !c.payer_control_number.trim().is_empty() {
                others.retain(|&j| {
                    let x = &self.claims[j];
                    x.payer_control_number.trim().is_empty() || x.payer_control_number == c.payer_control_number
                });
            }
            if others.is_empty() {
                continue;
            }
            self.claims[k].is_split_claim = true;
            self.claims[k].other_split_claims = others;
        }
    }

    /// SetAttached: claims attached to this etrans (by segment index).
    pub fn set_attached(&mut self, attaches: &[Etrans835Attach]) {
        for c in &mut self.claims {
            if let Some(a) = attaches.iter().find(|a| a.clp_segment_index as usize == c.clp_segment_index && a.etrans_num == self.etrans_num) {
                c.claim_num = a.claim_num;
                c.is_attached_to_claim = true;
            }
        }
    }

    pub fn unattached(&self) -> Vec<usize> {
        (0..self.claims.len()).filter(|&i| !self.claims[i].is_attached_to_claim).collect()
    }

    /// GetClaimMatches for the claims given.
    pub fn claim_matches(&self, idx: &[usize]) -> Vec<ClaimMatch> {
        idx.iter()
            .map(|&i| {
                let c = &self.claims[i];
                ClaimMatch {
                    claim_identifier: c.claim_tracking_number.clone(),
                    claim_fee: c.claim_fee.try_into().unwrap_or(0.0),
                    date_service_start: c.date_service_start,
                    date_service_end: c.date_service_end,
                    pat_fname: c.patient_name.fname.clone(),
                    pat_lname: c.patient_name.lname.clone(),
                    subscriber_id: c.subscriber_name.subscriber_id.clone(),
                    etrans_num: self.etrans_num,
                    is_reversal: c.is_reversal,
                    procs: c.procs.iter().filter(|p| p.proc_num != 0).cloned().collect(),
                    code_clp02: c.code_clp02.clone(),
                }
            })
            .collect()
    }

    /// GetPayerContactInfo.
    pub fn payer_contact_info(&self) -> String {
        if !self.payer_contact_bl.is_empty() {
            return self.payer_contact_bl.clone();
        }
        if !self.payer_contact_cx.is_empty() {
            return self.payer_contact_cx.clone();
        }
        self.payer_contact_ic.clone()
    }

    /// GetOtherNotDetachedSplitClaims.
    pub fn other_not_detached_split(&self, i: usize) -> Vec<usize> {
        self.claims[i].other_split_claims.iter().copied().filter(|&j| self.claims[j].claim_num != 0 || !self.claims[j].is_attached_to_claim).collect()
    }
}

/// X12ClaimMatch.
#[derive(Clone, Debug, Default)]
pub struct ClaimMatch {
    pub claim_identifier: String,
    pub claim_fee: f64,
    pub date_service_start: NaiveDate,
    pub date_service_end: NaiveDate,
    pub pat_fname: String,
    pub pat_lname: String,
    pub subscriber_id: String,
    pub etrans_num: i64,
    pub is_reversal: bool,
    pub procs: Vec<EraProc>,
    pub code_clp02: String,
}

/// Hx835_ShortClaimProc.
#[derive(Clone, Debug, Default)]
pub struct ShortClaimProc {
    pub claim_proc_num: i64,
    pub proc_num: i64,
    pub claim_num: i64,
    pub fee_billed: f64,
    pub ins_pay_est: f64,
    pub ded_applied: f64,
    pub status: ClaimProcStatus,
    pub ins_pay_amt: f64,
    pub write_off: f64,
    pub write_off_est: f64,
    pub write_off_est_override: f64,
    pub code_sent: String,
    pub allowed_override: f64,
    pub sec_date_entry: NaiveDate,
}

/// Etrans835Attach with DateTimeTrans (and ClinicNum, CarrierNum when asked) from the joins.
#[derive(Clone, Debug, Default)]
pub struct Attach {
    pub a: Etrans835Attach,
    pub date_time_trans: NaiveDateTime,
    pub clinic_num: i64,
    pub carrier_num: i64,
}

fn round2(x: f64) -> f64 {
    // Math.Round(x,2): banker's rounding on the double.
    let d = Decimal::from_str(&format!("{x}")).unwrap_or_default();
    d.round_dp_with_strategy(2, RoundingStrategy::MidpointNearestEven).try_into().unwrap_or(0.0)
}

/// (decimal)double: .NET Framework keeps 15 significant digits.
pub fn dec_from_f64(x: f64) -> Decimal {
    if x == 0.0 || !x.is_finite() {
        return Decimal::ZERO;
    }
    Decimal::from_scientific(&format!("{:.14e}", x)).unwrap_or_default()
}

fn dec_eq_f64(d: Decimal, x: f64) -> bool {
    dec_from_f64(x) == d
}

impl Era {
    /// Hx835_Claim.IsProcessed.
    pub fn is_processed(&self, i: usize, cps: &[ShortClaimProc], attaches: &[Attach]) -> bool {
        let c = &self.claims[i];
        let attach = attaches.iter().find(|x| x.a.etrans_num == self.etrans_num && x.a.claim_num == c.claim_num && x.a.clp_segment_index as usize == c.clp_segment_index);
        if c.claim_num == 0 || attach.is_none() {
            return false;
        }
        let split: Vec<i64> = attaches
            .iter()
            .filter(|x| x.a.etrans_num == self.etrans_num && x.a.clp_segment_index as usize == c.clp_segment_index && x.a.claim_num != c.claim_num)
            .map(|x| x.a.claim_num)
            .collect();
        let for_era: Vec<ShortClaimProc> = cps
            .iter()
            .filter(|p| {
                (p.claim_num == c.claim_num && [ClaimProcStatus::Received, ClaimProcStatus::Supplemental, ClaimProcStatus::Preauth].contains(&p.status))
                    || (split.contains(&p.claim_num) && [ClaimProcStatus::Received, ClaimProcStatus::Supplemental, ClaimProcStatus::NotReceived].contains(&p.status))
            })
            .cloned()
            .collect();
        if for_era.is_empty() {
            return false;
        }
        let supplemental = self.is_supplemental(i, attaches, &for_era);
        let mut unmatched = for_era.clone();
        let mut not_matched = 0;
        for p in &c.procs {
            match self.matched_claim_proc(c, p, &unmatched, supplemental) {
                Some(k) => {
                    unmatched.remove(k);
                }
                None => not_matched += 1,
            }
        }
        if not_matched > 0 {
            let sum_d = |f: &dyn Fn(&EraProc) -> Decimal| -> f64 { c.procs.iter().map(f).sum::<Decimal>().round_dp_with_strategy(2, RoundingStrategy::MidpointNearestEven).try_into().unwrap_or(0.0) };
            let sum_c = |f: &dyn Fn(&ShortClaimProc) -> f64| -> f64 { round2(for_era.iter().map(f).fold(0.0, |a, b| a + b)) };
            if sum_c(&|x| x.ded_applied) != sum_d(&|p| p.deductible_amt) {
                return false;
            }
            if sum_c(&|x| x.ins_pay_amt) != sum_d(&|p| p.ins_paid) {
                return false;
            }
            if sum_c(&|x| x.write_off) != sum_d(&|p| p.writeoff_amt) {
                return false;
            }
            if sum_c(&|x| x.allowed_override) != sum_d(&|p| p.allowed_amt) {
                return false;
            }
        }
        true
    }

    /// Hx835_Proc.TryGetMatchedClaimProc: the index in `list` of the claimproc matched.
    fn matched_claim_proc(&self, c: &EraClaim, p: &EraProc, list: &[ShortClaimProc], supplemental: bool) -> Option<usize> {
        for (k, cp) in list.iter().enumerate() {
            let basic = if cp.proc_num == 0 {
                false
            } else if p.proc_num == cp.proc_num {
                true
            } else if p.proc_code_billed != cp.code_sent {
                false
            } else if supplemental {
                cp.status == ClaimProcStatus::Supplemental
            } else {
                dec_eq_f64(p.proc_fee, cp.fee_billed) && [ClaimProcStatus::Received, ClaimProcStatus::NotReceived, ClaimProcStatus::Preauth].contains(&cp.status)
            };
            if !basic {
                continue;
            }
            let pay = if cp.status == ClaimProcStatus::Preauth { cp.ins_pay_est } else { cp.ins_pay_amt };
            let entered = cp.ded_applied != 0.0 || cp.allowed_override != -1.0 || cp.write_off != 0.0 || dec_eq_f64(p.ins_paid, pay);
            if cp.claim_num == c.claim_num && !entered {
                continue;
            }
            return Some(k);
        }
        None
    }

    /// Hx835_Claim.GetIsSupplemental.
    pub(crate) fn is_supplemental(&self, i: usize, attaches: &[Attach], cps: &[ShortClaimProc]) -> bool {
        let c = &self.claims[i];
        if c.claim_num == 0 {
            return false;
        }
        if c.is_reversal {
            return true;
        }
        if cps.iter().any(|x| x.claim_num == c.claim_num && x.sec_date_entry <= self.etrans_date_time.date() && x.status == ClaimProcStatus::Supplemental) {
            return true;
        }
        attaches.iter().any(|x| x.a.etrans_num != self.etrans_num && x.a.claim_num == c.claim_num && x.date_time_trans < self.etrans_date_time)
    }
}

impl Session {
    /// Hx835_ShortClaimProc.RefreshForClaims.
    pub fn era_short_claim_procs(&mut self, claim_nums: &[i64]) -> Result<Vec<ShortClaimProc>> {
        if claim_nums.is_empty() {
            return Ok(vec![]);
        }
        let list = claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT ClaimProcNum,ProcNum,ClaimNum,FeeBilled,InsPayEst,DedApplied,Status,InsPayAmt,WriteOff,WriteOffEst,WriteOffEstOverride,CodeSent,AllowedOverride,SecDateEntry FROM claimproc WHERE ClaimNum IN({list})"
        );
        Ok(self
            .db
            .rows(&sql, ())?
            .into_iter()
            .map(|r| ShortClaimProc {
                claim_proc_num: r[0].as_i64(),
                proc_num: r[1].as_i64(),
                claim_num: r[2].as_i64(),
                fee_billed: r[3].as_f64(),
                ins_pay_est: r[4].as_f64(),
                ded_applied: r[5].as_f64(),
                status: ClaimProcStatus(r[6].as_i64()),
                ins_pay_amt: r[7].as_f64(),
                write_off: r[8].as_f64(),
                write_off_est: r[9].as_f64(),
                write_off_est_override: r[10].as_f64(),
                code_sent: r[11].as_str(),
                allowed_override: r[12].as_f64(),
                sec_date_entry: r[13].as_date(),
            })
            .collect())
    }

    fn attach_rows(&mut self, sql: &str, full: bool) -> Result<Vec<Attach>> {
        let rows = self.db.rows(sql, ())?;
        Ok(rows
            .into_iter()
            .map(|r| Attach {
                a: Etrans835Attach {
                    etrans835_attach_num: r[0].as_i64(),
                    etrans_num: r[1].as_i64(),
                    claim_num: r[2].as_i64(),
                    clp_segment_index: r[3].as_i64() as i32,
                    date_time_entry: r[4].as_date_time(),
                },
                date_time_trans: if r.len() > 5 { r[5].as_date_time() } else { cd_model::table::MIN_DATETIME },
                clinic_num: if full { r[6].as_i64() } else { 0 },
                carrier_num: if full { r[7].as_i64() } else { 0 },
            })
            .collect())
    }

    /// Etrans835Attaches.GetForEtrans: simple (no joins) or with DateTimeTrans, ClinicNum and CarrierNum.
    pub fn era_attaches_for_etrans(&mut self, simple: bool, etrans_nums: &[i64]) -> Result<Vec<Attach>> {
        if etrans_nums.is_empty() {
            return Ok(vec![]);
        }
        let list = etrans_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let cols = "etrans835attach.Etrans835AttachNum,etrans835attach.EtransNum,etrans835attach.ClaimNum,etrans835attach.ClpSegmentIndex,etrans835attach.DateTimeEntry";
        let sql = if simple {
            format!("SELECT {cols} FROM etrans835attach WHERE etrans835attach.EtransNum IN ({list}) ORDER BY etrans835attach.DateTimeEntry")
        } else {
            format!(
                "SELECT {cols},etrans.DateTimeTrans,claim.ClinicNum,insplan.CarrierNum FROM etrans835attach \
                INNER JOIN etrans ON etrans.EtransNum=etrans835attach.EtransNum \
                INNER JOIN claim ON claim.ClaimNum=etrans835attach.ClaimNum \
                INNER JOIN insplan ON insplan.PlanNum=claim.PlanNum \
                WHERE etrans835attach.EtransNum IN ({list}) ORDER BY etrans835attach.DateTimeEntry"
            )
        };
        self.attach_rows(&sql, !simple)
    }

    /// Etrans835Attaches.GetForEtransNumOrClaimNums.
    pub fn era_attaches_for_etrans_or_claims(&mut self, simple: bool, etrans_nums: &[i64], claim_nums: &[i64]) -> Result<Vec<Attach>> {
        if etrans_nums.is_empty() && claim_nums.is_empty() {
            return Ok(vec![]);
        }
        let mut wh = vec![];
        if !claim_nums.is_empty() {
            wh.push(format!("etrans835attach.ClaimNum IN ({})", claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")));
        }
        if !simple && !etrans_nums.is_empty() {
            wh.push(format!("etrans.EtransNum IN ({})", etrans_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")));
        }
        if wh.is_empty() {
            return Ok(vec![]);
        }
        let cols = "etrans835attach.Etrans835AttachNum,etrans835attach.EtransNum,etrans835attach.ClaimNum,etrans835attach.ClpSegmentIndex,etrans835attach.DateTimeEntry";
        let sql = format!(
            "SELECT {cols}{} FROM etrans835attach {}WHERE {} ORDER BY etrans835attach.DateTimeEntry",
            if simple { "" } else { ",etrans.DateTimeTrans" },
            if simple { "" } else { "INNER JOIN etrans ON etrans.EtransNum=etrans835attach.EtransNum " },
            wh.join(" OR ")
        );
        self.attach_rows(&sql, false)
    }

    /// The rest of new X835(...): the attaches set, then claims matched for those not attached
    /// (SetClaimNumsForUnattached).
    pub fn era_load(&mut self, x: &X12, tran_set_id: &str, etrans: &Etrans, attaches: Option<&[Etrans835Attach]>) -> Result<Era> {
        let today = self.today();
        let mut era = Era::parse(x, tran_set_id, etrans.etrans_num, etrans.date_time_trans, today).map_err(crate::Error)?;
        if let Some(a) = attaches {
            if !a.is_empty() {
                era.set_attached(a);
            }
        }
        let un = era.unattached();
        let matches = era.claim_matches(&un);
        if let Some(nums) = self.claims_from_x12(&matches)? {
            for (k, &i) in un.iter().enumerate() {
                era.claims[i].claim_num = nums[k];
                era.claims[i].is_attached_to_claim = false;
            }
        }
        Ok(era)
    }

    /// Claims.GetClaimFromX12: a claim number (or 0) for each match, or None when there is nothing to go on.
    pub fn claims_from_x12(&mut self, matches: &[ClaimMatch]) -> Result<Option<Vec<i64>>> {
        if matches.is_empty() {
            return Ok(None);
        }
        let strict = self.db.pref("EraStrictClaimMatching")?.as_deref() == Some("1");
        let mut dates: Vec<NaiveDate> = vec![];
        let (mut dmin, mut dmax) = (MIN_DATE, MIN_DATE);
        if strict {
            for m in matches {
                dates.extend(dates_in_range(m.date_service_start, m.date_service_end));
                for p in &m.procs {
                    dates.extend(dates_in_range(p.date_service_start, p.date_service_end));
                }
            }
            let mut d2: Vec<NaiveDate> = vec![];
            for d in dates {
                if !d2.contains(&d) {
                    d2.push(d);
                }
            }
            dates = d2.into_iter().filter(|d| d.year() >= 1900).collect();
            if dates.is_empty() {
                return Ok(None);
            }
        } else {
            if let Some(d) = matches.iter().filter(|m| m.date_service_start.year() >= 1900).map(|m| m.date_service_start).min() {
                dmin = d;
            }
            if let Some(d) = matches.iter().filter(|m| m.date_service_end.year() >= 1900).map(|m| m.date_service_end).max() {
                dmax = d;
            }
            if dmin.year() < 1880 || dmax.year() < 1880 {
                return Ok(None);
            }
        }
        // Grouped by etrans, then claim identifier, in order of first appearance.
        let mut groups: Vec<(i64, Vec<(String, Vec<usize>)>)> = vec![];
        for (k, m) in matches.iter().enumerate() {
            let gi = match groups.iter().position(|g| g.0 == m.etrans_num) {
                Some(g) => g,
                None => {
                    groups.push((m.etrans_num, vec![]));
                    groups.len() - 1
                }
            };
            let ids = &mut groups[gi].1;
            match ids.iter().position(|x| x.0 == m.claim_identifier) {
                Some(x) => ids[x].1.push(k),
                None => ids.push((m.claim_identifier.clone(), vec![k])),
            }
        }
        let mut fees: Vec<f64> = vec![];
        let mut fee_of: Vec<Vec<f64>> = vec![];
        for g in &groups {
            let mut v = vec![];
            for (_, ks) in &g.1 {
                let fee = ks.iter().fold(0.0, |a, &k| a + if matches[k].is_reversal { 0.0 } else { matches[k].claim_fee });
                v.push(fee);
                if !fees.contains(&fee) {
                    fees.push(fee);
                }
            }
            fee_of.push(v);
        }
        let fee_list = fees.iter().map(|f| f2_double(*f)).collect::<Vec<_>>().join(",");
        let pd = |d: NaiveDate| d.format("'%Y-%m-%d'").to_string();
        let inner_where = if strict {
            format!("DateService IN ({})", dates.iter().map(|d| pd(*d)).collect::<Vec<_>>().join(","))
        } else {
            format!("(DateService>={} AND DateService<={})", dmin.format("'%Y-%m-%d 00:00:00'"), dmax.format("'%Y-%m-%d 23:59:59'"))
        };
        let min_for_preauth = if strict { *dates.iter().min().unwrap() } else { dmin };
        let sql = format!(
            "SELECT a.ClaimNum,a.ClaimIdentifier,a.ClaimStatus,a.ClaimFee,a.DateService,patient.LName,patient.FName,inssub.SubscriberID
				FROM (
					SELECT claim.ClaimNum,claim.ClaimIdentifier,claim.ClaimStatus,ROUND(ClaimFee, 2) ClaimFee,claim.DateService,claim.PatNum,claim.InsSubNum,claim.PlanNum
					FROM claim
					WHERE {inner_where}
					UNION
					SELECT claim.ClaimNum,claim.ClaimIdentifier,claim.ClaimStatus,ROUND(ClaimFee, 2) ClaimFee,claim.DateService,claim.PatNum,claim.InsSubNum,claim.PlanNum
					FROM claim
					WHERE ClaimType='PreAuth' AND DateService='0001-01-01' AND SecDateEntry>{}-INTERVAL 1 YEAR
				) a
				INNER JOIN patient ON patient.PatNum=a.PatNum
				INNER JOIN inssub ON inssub.InsSubNum=a.InsSubNum AND a.PlanNum=inssub.PlanNum
				WHERE ClaimFee IN ({fee_list})",
            pd(min_for_preauth)
        );
        struct Row {
            claim_num: i64,
            ident: String,
            fee: f64,
            lname: String,
            fname: String,
            sub_id: String,
        }
        let mut by_date: Vec<(NaiveDate, Vec<Row>)> = vec![];
        for r in self.db.rows(&sql, ())? {
            let d = r[4].as_date();
            let row = Row { claim_num: r[0].as_i64(), ident: r[1].as_str(), fee: r[3].as_f64(), lname: r[5].as_str(), fname: r[6].as_str(), sub_id: r[7].as_str() };
            match by_date.iter().position(|x| x.0 == d) {
                Some(i) => by_date[i].1.push(row),
                None => by_date.push((d, vec![row])),
            }
        }
        // Claimprocs for the procedures the ERA names.
        let mut era_procs: Vec<i64> = vec![];
        for g in &groups {
            for (_, ks) in &g.1 {
                for &k in ks {
                    for p in &matches[k].procs {
                        if !era_procs.contains(&p.proc_num) {
                            era_procs.push(p.proc_num);
                        }
                    }
                }
            }
        }
        let cps_all: Vec<ClaimProc> = if era_procs.is_empty() {
            vec![]
        } else {
            self.db.select::<ClaimProc>(&format!("WHERE ProcNum IN({}) AND Status IN (0,1,2,5,7)", era_procs.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")), ())?
        };
        let cps_account: Vec<&ClaimProc> = cps_all.iter().filter(|c| c.status != ClaimProcStatus::Preauth).collect();
        let cps_tp: Vec<&ClaimProc> = cps_all.iter().filter(|c| c.status == ClaimProcStatus::Preauth).collect();
        let pat_plans: Vec<PatPlan> = if cps_all.is_empty() {
            vec![]
        } else {
            self.db.select::<PatPlan>(&format!("WHERE InsSubNum IN({})", cps_all.iter().map(|c| c.ins_sub_num.to_string()).collect::<Vec<_>>().join(",")), ())?
        };
        let ordinal_of = |c: &ClaimProc| -> i64 { pat_plans.iter().filter(|y| y.pat_num == c.pat_num).find(|y| y.ins_sub_num == c.ins_sub_num).map_or(0, |y| y.ordinal as i64) };
        let mut out = vec![0i64; matches.len()];
        for (gi, g) in groups.iter().enumerate() {
            for (ii, (_ident, ks)) in g.1.iter().enumerate() {
                let m = &matches[ks[0]];
                let era_proc_nums: Vec<i64> = ks.iter().flat_map(|&k| matches[k].procs.iter().map(|p| p.proc_num)).collect();
                let total_fee = fee_of[gi][ii];
                let mut db: Vec<&Row> = vec![];
                for (d, rows) in &by_date {
                    if (*d >= m.date_service_start && *d <= m.date_service_end) || d.year() == 1 {
                        db.extend(rows.iter().filter(|r| r.fee == total_fee));
                    }
                }
                let set = |out: &mut Vec<i64>, n: i64| {
                    for &k in ks {
                        out[k] = n;
                    }
                };
                // ProcNum with PlanNum and ordinal (x and y formats).
                if let Some(p) = m.procs.first().filter(|p| matches!(p.matching_version(), MatchingFormat::X | MatchingFormat::Y)) {
                    let mut claim_keys: Vec<i64> = vec![];
                    for c in &cps_all {
                        let ok = era_proc_nums.contains(&c.proc_num)
                            && match p.matching_version() {
                                MatchingFormat::X => c.plan_num == p.plan_num,
                                _ => c.plan_num.to_string().ends_with(&p.partial_plan_num.to_string()),
                            }
                            && ordinal_of(c) == p.plan_ordinal;
                        if ok && !claim_keys.contains(&c.claim_num) {
                            claim_keys.push(c.claim_num);
                        }
                    }
                    if claim_keys.len() == 1 {
                        set(&mut out, claim_keys[0]);
                        continue;
                    }
                }
                // ProcNum with claim identifier.
                if !m.claim_identifier.is_empty() && m.claim_identifier != "0" {
                    let mut keys: Vec<i64> = vec![];
                    for c in cps_all.iter().filter(|c| era_proc_nums.contains(&c.proc_num)) {
                        if !keys.contains(&c.claim_num) {
                            keys.push(c.claim_num);
                        }
                    }
                    let mut found: Vec<usize> = vec![];
                    'outer: for key in keys {
                        for (i, r) in db.iter().enumerate() {
                            if key != r.claim_num || m.claim_identifier != r.ident {
                                continue;
                            }
                            found.push(i);
                            if found.len() > 1 {
                                break;
                            }
                        }
                        if found.len() > 1 {
                            break 'outer;
                        }
                    }
                    if found.len() == 1 {
                        set(&mut out, db[found[0]].claim_num);
                        continue;
                    }
                }
                // ProcNum with CLP02.
                let by_ord = |o: i64| -> Vec<&ClaimProc> {
                    cps_account.iter().copied().filter(|x| era_proc_nums.contains(&x.proc_num) && pat_plans.iter().any(|y| y.ins_sub_num == x.ins_sub_num && y.pat_num == x.pat_num && y.ordinal as i64 == o)).collect()
                };
                let cps: Vec<&ClaimProc> = match m.code_clp02.as_str() {
                    "1" | "19" => by_ord(1),
                    "2" | "20" => by_ord(2),
                    "3" | "21" => by_ord(3),
                    "4" | "22" | "23" => cps_account.iter().copied().filter(|x| era_proc_nums.contains(&x.proc_num)).collect(),
                    "25" => cps_tp.iter().copied().filter(|x| era_proc_nums.contains(&x.proc_num)).collect(),
                    _ => vec![],
                };
                if let Some(first) = cps.first() {
                    let key = first.claim_num;
                    if cps.iter().all(|x| x.claim_num == key) {
                        set(&mut out, key);
                        continue;
                    }
                }
                // Claim identifier, exact then by beginning.
                let mut found: Vec<usize> = vec![];
                if !m.claim_identifier.is_empty() && m.claim_identifier != "0" {
                    for (i, r) in db.iter().enumerate() {
                        if r.ident == m.claim_identifier {
                            found.push(i);
                        }
                    }
                    if found.is_empty() && m.claim_identifier.encode_utf16().count() > 15 {
                        for (i, r) in db.iter().enumerate() {
                            if r.ident.starts_with(&m.claim_identifier) {
                                found.push(i);
                            }
                        }
                    }
                }
                if found.len() == 1 {
                    set(&mut out, db[found[0]].claim_num);
                    continue;
                }
                // Patient names, then subscriber ID.
                let lname = m.pat_lname.trim().to_lowercase();
                let rows: Vec<&Row> = db.iter().copied().filter(|r| r.lname.trim().to_lowercase() == lname).collect();
                let fname = m.pat_fname.trim().to_lowercase();
                let mut exact = vec![];
                let mut part = vec![];
                for r in rows {
                    let f = r.fname.trim().to_lowercase();
                    if f == fname {
                        exact.push(r);
                    } else if f.encode_utf16().count() >= 2 && fname.starts_with(&f) {
                        part.push(r);
                    }
                }
                let rows = if !exact.is_empty() { exact } else { part };
                let sid = m.subscriber_id.trim().to_uppercase();
                let mut exact = vec![];
                let mut part = vec![];
                let cut = |s: &str, n: usize| -> String {
                    let c: Vec<char> = s.chars().collect();
                    c[..c.len() - n].iter().collect()
                };
                for r in rows {
                    let db_id = r.sub_id.trim().to_uppercase();
                    let dl = db_id.chars().count();
                    let sl = sid.chars().count();
                    if db_id == sid {
                        exact.push(r);
                    } else if dl >= 3 && (sid == cut(&db_id, 1) || sid == cut(&db_id, 2)) {
                        part.push(r);
                    } else if sl >= 3 && (db_id == cut(&sid, 1) || db_id == cut(&sid, 2)) {
                        part.push(r);
                    } else if sl >= 3 && db_id.trim_start_matches('0') == sid {
                        part.push(r);
                    } else if dl >= 3 && sid.trim_start_matches('0') == db_id {
                        part.push(r);
                    }
                }
                let rows = if !exact.is_empty() { exact } else { part };
                set(&mut out, if rows.len() == 1 { rows[0].claim_num } else { 0 });
            }
        }
        Ok(Some(out))
    }
}

/// MiscUtils.GetDatesInRange.
fn dates_in_range(a: NaiveDate, b: NaiveDate) -> Vec<NaiveDate> {
    if a != MIN_DATE && b == MIN_DATE {
        return vec![a];
    }
    if a == MIN_DATE && b != MIN_DATE {
        return vec![b];
    }
    if a == MIN_DATE && b == MIN_DATE {
        return vec![];
    }
    let mut out = vec![];
    let mut d = a;
    while d <= b {
        out.push(d);
        d = d.succ_opt().unwrap();
    }
    out
}

/// The ERA list's filters (FormEtrans835s).
#[derive(Clone, Debug, Default)]
pub struct EraFilter {
    pub from: String,
    pub to: String,
    pub carrier: String,
    pub check_trace: String,
    pub amount_min: String,
    pub amount_max: String,
    pub control_id: String,
    /// Statuses chosen; Finalized brings the two detached kinds with it.
    pub statuses: Vec<X835Status>,
}

/// A row of the ERA list.
#[derive(Clone, Debug, Default)]
pub struct EraRow {
    pub etrans: Etrans,
    pub e835: Etrans835,
}

impl EraRow {
    /// Patient Name, Carrier Name, Status, Date, Amount, Code, Note.
    pub fn cells(&self) -> Vec<String> {
        let status = match self.e835.status {
            X835Status::FinalizedSomeDetached | X835Status::FinalizedAllDetached => "Finalized*".to_string(),
            s => s.name().to_string(),
        };
        vec![
            self.e835.patient_name.clone(),
            self.e835.payer_name.clone(),
            status,
            self.etrans.date_time_trans.format("%Y-%m-%d").to_string(),
            f2_double(self.e835.ins_paid),
            self.e835.payment_method_code.clone(),
            self.etrans.note.clone(),
        ]
    }
}

/// The ERA window (FormEtrans835Edit) and what it read.
#[derive(Clone, Debug, Default)]
pub struct EraView {
    pub etrans: Etrans,
    pub message_text: String,
    pub era: Era,
    /// Attaches for the ERA's etrans and claims (RefreshAttachesAndClaimProcsFromDb).
    pub attaches: Vec<Attach>,
    pub cps: Vec<ShortClaimProc>,
    pub note: String,
}

/// The ERA window's header boxes.
#[derive(Clone, Debug, Default)]
pub struct EraHeader {
    pub payment_amount: String,
    pub date_effective: String,
}

impl EraView {
    /// The Recd column: X when processed, N/A when detached by hand.
    pub fn recd(&self, i: usize) -> String {
        let c = &self.era.claims[i];
        if self.era.is_processed(i, &self.cps, &self.attaches) {
            "X".into()
        } else if c.is_attached_to_claim && c.claim_num == 0 {
            "N/A".into()
        } else {
            String::new()
        }
    }

    /// Recd, Patient, DateService, Claim Identifier, Payor Control#, Status, ClaimFee, InsPaid, PatPort, Deduct, Writeoff.
    pub fn claim_rows(&self) -> Vec<Vec<String>> {
        (0..self.era.claims.len())
            .map(|i| {
                let c = &self.era.claims[i];
                let mut dos = crate::format::short_date_raw(c.date_service_start);
                if c.date_service_end > c.date_service_start {
                    dos += &format!(" to {}", crate::format::short_date_raw(c.date_service_end));
                }
                vec![
                    self.recd(i),
                    c.patient_name.to_string(),
                    dos,
                    c.claim_tracking_number.clone(),
                    c.payer_control_number.clone(),
                    c.status_code_descript.clone(),
                    f2(c.claim_fee),
                    f2(c.ins_paid),
                    f2(c.patient_portion_amt),
                    f2(c.patient_deduct_amt),
                    f2(c.writeoff_amt),
                ]
            })
            .collect()
    }

    /// NPI, FiscalPeriod, Reason, ReasonCode, RefIdent, AdjAmt.
    pub fn prov_adj_rows(&self) -> Vec<Vec<String>> {
        self.era
            .prov_adjs
            .iter()
            .map(|a| vec![a.npi.clone(), crate::format::short_date_raw(a.date_fiscal_period), a.reason_code_descript.clone(), a.reason_code.clone(), a.ref_identification.clone(), f2(a.adj_amt)])
            .collect()
    }

    /// Claims paid, provider adjustments, and their difference.
    pub fn footer(&self) -> (String, String, String) {
        let paid: Decimal = self.era.claims.iter().map(|c| c.ins_paid).sum();
        let adj: Decimal = self.era.prov_adjs.iter().map(|a| a.adj_amt).sum();
        (f2(paid), f2(adj), f2(paid - adj))
    }

    pub fn header(&self) -> EraHeader {
        let e = &self.era;
        EraHeader {
            payment_amount: if e.is_credit { f2(e.ins_paid) } else { format!("-{}", f2(e.ins_paid)) },
            date_effective: if e.date_effective.year() > 1880 { crate::format::short_date_raw(e.date_effective) } else { String::new() },
        }
    }
}

/// The parts of FormEtrans835ClaimEdit (one claim's explanation of benefits).
#[derive(Clone, Debug, Default)]
pub struct ClaimEob {
    pub title: String,
    pub subscriber: String,
    pub patient: String,
    pub date_service: String,
    pub claim_identifier: String,
    pub payor_control_num: String,
    pub status: String,
    pub claim_fee: String,
    pub ins_paid: String,
    pub ins_paid_calc: String,
    pub pat_resp: String,
    pub date_payer_received: String,
    /// Reason, AdjAmt, Remarks.
    pub adjustments: Vec<Vec<String>>,
    pub adj_sum: String,
    /// ProcNum, ProcCode, ProcDescript, FeeBilled, InsPaid, PatPort, Deduct, Writeoff.
    pub procs: Vec<Vec<String>>,
    pub proc_adj_sum: String,
    /// Description, Value.
    pub adjudication: Vec<Vec<String>>,
    /// Description, Amt.
    pub supplemental: Vec<Vec<String>>,
}

/// Dollars of the database's double, as DateTime.ToString() shows dates in the audit text.
fn dt_text(d: NaiveDateTime) -> String {
    d.format("%-m/%-d/%Y %-I:%M:%S %p").to_string()
}

impl Session {
    /// X835.GetStatus(): the ERA's status from its claims, attaches and claimprocs.
    pub fn era_status(&mut self, era: &Era) -> Result<X835Status> {
        let claim_nums: Vec<i64> = era.claims.iter().map(|c| c.claim_num).filter(|n| *n != 0).collect();
        let claims: Vec<(i64, String)> = if claim_nums.is_empty() {
            vec![]
        } else {
            self.db
                .rows(&format!("SELECT ClaimNum,ClaimStatus FROM claim WHERE ClaimNum IN ({})", claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")), ())?
                .into_iter()
                .map(|r| (r[0].as_i64(), r[1].as_str()))
                .collect()
        };
        let (attaches, cps) = self.era_refresh(era)?;
        let paid_claims: Vec<i64> = if claim_nums.is_empty() {
            vec![]
        } else {
            self.db
                .rows(&format!("SELECT ClaimNum FROM claimproc WHERE ClaimNum IN({}) AND ClaimPaymentNum!=0", claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")), ())?
                .into_iter()
                .map(|r| r[0].as_i64())
                .collect()
        };
        Ok(era_status_from(era, &claims, &paid_claims, &cps, &attaches))
    }

    /// RefreshAttachesAndClaimProcsFromDb.
    pub fn era_refresh(&mut self, era: &Era) -> Result<(Vec<Attach>, Vec<ShortClaimProc>)> {
        let mut claim_nums: Vec<i64> = era.claims.iter().map(|c| c.claim_num).filter(|n| *n != 0).collect();
        let attaches = self.era_attaches_for_etrans_or_claims(false, &[era.etrans_num], &claim_nums)?;
        let mut extra: Vec<i64> = vec![];
        for a in &attaches {
            if a.a.claim_num != 0 && !extra.contains(&a.a.claim_num) {
                extra.push(a.a.claim_num);
            }
        }
        claim_nums.extend(extra);
        let cps = self.era_short_claim_procs(&claim_nums)?;
        Ok((attaches, cps))
    }

    /// Etrans835s.Upsert: the list row for an ERA (payer, check, amount, patient names, status).
    pub fn era_upsert_etrans835(&mut self, etrans_num: i64, era: &Era, auto: Option<X835AutoProcessed>) -> Result<()> {
        let old = self.db.select::<Etrans835>("WHERE EtransNum = ?", (etrans_num,))?.into_iter().next();
        let mut e = old.clone().unwrap_or(Etrans835 { etrans_num, ..Default::default() });
        if let Some(a) = auto {
            e.auto_processed = a;
        }
        e.payer_name = era.payer_name.clone();
        e.trans_ref_num = era.trans_ref_num.clone();
        e.ins_paid = era.ins_paid.try_into().unwrap_or(0.0);
        e.control_id = era.control_id.clone();
        e.payment_method_code = era.payment_method_code.clone();
        let mut names: Vec<String> = vec![];
        for c in &era.claims {
            let n = c.patient_name.to_string();
            if !names.contains(&n) {
                names.push(n);
            }
        }
        e.patient_name = names.first().cloned().unwrap_or_default();
        if names.len() > 1 {
            e.patient_name = format!("({})", names.len());
        }
        e.status = self.era_status(era)?;
        match old {
            None => {
                self.db.insert(&mut e)?;
            }
            Some(o) => {
                self.db.update(&e, &o)?;
            }
        }
        Ok(())
    }

    pub(crate) fn etrans_message(&mut self, num: i64) -> Result<String> {
        Ok(self.db.rows("SELECT MessageText FROM etransmessagetext WHERE EtransMessageTextNum=?", (num,))?.first().map_or(String::new(), |r| r[0].as_str()))
    }

    /// EtransL.AddMissingEtrans835s: list rows for ERAs imported in the date range that have none yet.
    pub fn era_add_missing_etrans835s(&mut self, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Result<()> {
        let from = from.unwrap_or(MIN_DATE);
        let to = to.unwrap_or(NaiveDate::from_ymd_opt(9999, 12, 31).unwrap());
        let sql = format!(
            "SELECT etrans.EtransNum FROM etrans LEFT JOIN etrans835 ON etrans835.EtransNum=etrans.EtransNum WHERE etrans.Etype=27 AND DATE(etrans.DateTimeTrans) >= {} AND DATE(etrans.DateTimeTrans) <= {} AND etrans835.Etrans835Num IS NULL",
            from.format("'%Y-%m-%d'"),
            to.format("'%Y-%m-%d'")
        );
        let nums: Vec<i64> = self.db.rows(&sql, ())?.into_iter().map(|r| r[0].as_i64()).collect();
        if nums.is_empty() {
            return Ok(());
        }
        let list = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let etranss = self.db.select::<Etrans>(&format!("WHERE EtransNum IN ({list})"), ())?;
        for et in etranss {
            let text = self.etrans_message(et.etrans_message_text_num)?;
            let attaches: Vec<Etrans835Attach> = self.era_attaches_for_etrans(true, &[et.etrans_num])?.into_iter().map(|a| a.a).collect();
            let x = X12::parse(&text).map_err(crate::Error)?;
            let era = self.era_load(&x, &et.tran_set_id835, &et, Some(&attaches))?;
            self.era_upsert_etrans835(et.etrans_num, &era, None)?;
        }
        Ok(())
    }

    /// The ERA list (FormEtrans835s.FillGrid): missing list rows added for the dates, then the rows that pass the
    /// filters, in etrans order.
    pub fn era_list(&mut self, f: &EraFilter) -> Result<Vec<EraRow>> {
        let from = if f.from.trim().is_empty() { None } else { crate::format::parse_short_date(&f.from).or_else(|| NaiveDate::parse_from_str(&f.from, "%Y-%m-%d").ok()) };
        let to = if f.to.trim().is_empty() { None } else { crate::format::parse_short_date(&f.to).or_else(|| NaiveDate::parse_from_str(&f.to, "%Y-%m-%d").ok()) };
        self.era_add_missing_etrans835s(from, to)?;
        let mut statuses = f.statuses.clone();
        if statuses.contains(&X835Status::Finalized) {
            statuses.push(X835Status::FinalizedAllDetached);
            statuses.push(X835Status::FinalizedSomeDetached);
        }
        let esc = |s: &str| s.to_lowercase().trim().replace('\\', "\\\\").replace('\'', "\\'");
        let mut join = vec![];
        if !f.carrier.is_empty() {
            join.push(format!("LOWER(TRIM(etrans835.PayerName)) LIKE '%{}%'", esc(&f.carrier)));
        }
        if !f.check_trace.is_empty() {
            join.push(format!("LOWER(TRIM(etrans835.TransRefNum)) LIKE '%{}%'", esc(&f.check_trace)));
        }
        let min = if f.amount_min.is_empty() { None } else { Some(pin_decimal(&f.amount_min)) };
        let max = if f.amount_max.is_empty() { None } else { Some(pin_decimal(&f.amount_max)) };
        if let Some(m) = min.filter(|m| !m.is_sign_negative()) {
            join.push(format!("etrans835.InsPaid >= {m}"));
        }
        if let Some(m) = max.filter(|m| !m.is_sign_negative()) {
            join.push(format!("etrans835.InsPaid <= {m}"));
        }
        if !f.control_id.is_empty() {
            join.push(format!("LOWER(TRIM(etrans835.ControlId)) LIKE '%{}%'", esc(&f.control_id)));
        }
        if !statuses.is_empty() {
            join.push(format!("etrans835.Status IN ({})", statuses.iter().map(|s| s.0.to_string()).collect::<Vec<_>>().join(",")));
        }
        let mut sql = "SELECT etrans835.Etrans835Num FROM etrans835 INNER JOIN etrans on etrans.EtransNum=etrans835.EtransNum ".to_string();
        if !join.is_empty() {
            sql += &format!(" AND {}", join.join(" AND "));
        }
        let mut wh = vec![];
        if let Some(d) = from {
            wh.push(format!("DATE(etrans.DateTimeTrans) >= {}", d.format("'%Y-%m-%d'")));
        }
        wh.push(format!("DATE(etrans.DateTimeTrans) <= {}", to.unwrap_or(NaiveDate::from_ymd_opt(9999, 12, 31).unwrap()).format("'%Y-%m-%d'")));
        sql += &format!(" WHERE {}", wh.join(" AND "));
        let e835_nums: Vec<i64> = self.db.rows(&sql, ())?.into_iter().map(|r| r[0].as_i64()).collect();
        if e835_nums.is_empty() {
            return Ok(vec![]);
        }
        let e835s = self.db.select::<Etrans835>(&format!("WHERE Etrans835Num IN ({})", e835_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")), ())?;
        let etranss = self.db.select::<Etrans>(&format!("WHERE EtransNum IN ({})", e835s.iter().map(|e| e.etrans_num.to_string()).collect::<Vec<_>>().join(",")), ())?;
        Ok(etranss
            .into_iter()
            .filter_map(|et| {
                let e = e835s.iter().find(|e| e.etrans_num == et.etrans_num)?.clone();
                Some(EraRow { etrans: et, e835: e })
            })
            .collect())
    }

    /// The list window opening (with EraRefreshOnLoad): its audit entry.
    pub fn era_list_open(&mut self) -> Result<bool> {
        let refresh = self.db.pref("EraRefreshOnLoad")?.as_deref() == Some("1");
        if refresh {
            let user = self.user.clone();
            crate::security_log::write(&mut self.db, &user, EnumPermType::InsPayCreate, 0, "Window 'Electronic EOBs - ERA 835s' opened.", 0)?;
        }
        Ok(refresh)
    }

    /// EtransL.ViewFormForEra and FormEtrans835Edit_Load.
    pub fn era_view_open(&mut self, etrans_num: i64) -> Result<EraView> {
        self.era_view_open_eob(etrans_num, None)
    }

    /// The ERA window for one EOB: `tran_set_id` is the one picked in FormEtrans835PickEob when the 835 holds several
    /// and none was saved (the window shows the EOB picked; nothing is saved about the choice).
    pub fn era_view_open_eob(&mut self, etrans_num: i64, tran_set_id: Option<&str>) -> Result<EraView> {
        let Some(etrans) = self.db.select_one::<Etrans>(etrans_num)? else {
            return crate::fail("ERA could not be found, it was most likely deleted.");
        };
        let text = self.etrans_message(etrans.etrans_message_text_num)?;
        let x = X12::parse(&text).map_err(crate::Error)?;
        if tran_set_id.is_none() && x.tran_set_ids().len() >= 2 && etrans.tran_set_id835.is_empty() {
            return crate::fail("This 835 holds more than one EOB; pick one first.");
        }
        let id = tran_set_id.map(|t| t.to_string()).unwrap_or_else(|| etrans.tran_set_id835.clone());
        let attaches: Vec<Etrans835Attach> = self.era_attaches_for_etrans(true, &[etrans.etrans_num])?.into_iter().map(|a| a.a).collect();
        let era = self.era_load(&x, &id, &etrans, Some(&attaches))?;
        let (attaches, cps) = self.era_refresh(&era)?;
        Ok(EraView { note: etrans.note.clone(), etrans, message_text: text, era, attaches, cps })
    }

    /// FormEtrans835ClaimEdit for one claim of the ERA.
    pub fn era_claim_eob(&mut self, v: &EraView, i: usize) -> Result<ClaimEob> {
        let c = &v.era.claims[i];
        let mut eob = ClaimEob::default();
        let adj_sum: Decimal = c.claim_adjustments.iter().map(|a| a.adj_amt).sum();
        eob.adjustments = c.claim_adjustments.iter().map(|a| vec![a.reason_descript.clone(), f2(a.adj_amt), a.adjust_remarks.clone()]).collect();
        eob.adj_sum = f2(adj_sum);
        let mut proc_adj_sum = Decimal::ZERO;
        for p in &c.procs {
            let descript = self
                .db
                .rows("SELECT AbbrDesc FROM procedurecode WHERE ProcCode=?", (p.proc_code_adjudicated.clone(),))?
                .first()
                .map_or(String::new(), |r| r[0].as_str());
            eob.procs.push(vec![
                if p.proc_num == 0 { String::new() } else { p.proc_num.to_string() },
                p.proc_code_adjudicated.clone(),
                descript,
                f2(p.proc_fee),
                f2(p.ins_paid),
                f2(p.patient_portion_amt),
                f2(p.deductible_amt),
                f2(p.writeoff_amt),
            ]);
            proc_adj_sum += p.adjustments.iter().map(|a| a.adj_amt).sum::<Decimal>();
        }
        eob.proc_adj_sum = f2(proc_adj_sum);
        eob.adjudication = c.adjudication_info.iter().map(|f| vec![f.field_name.clone(), f.field_value.clone()]).collect();
        eob.supplemental = c.supplemental_info.iter().map(|f| vec![f.field_name.clone(), f.field_value.clone()]).collect();
        eob.title = "Claim Explanation of Benefits (EOB)".into();
        if !c.npi.is_empty() {
            eob.title += &format!(" - NPI: {}", c.npi);
        }
        eob.title += &format!(" - Patient: {}", c.patient_name);
        eob.subscriber = c.subscriber_name.to_string();
        eob.patient = c.patient_name.to_string();
        eob.date_service = crate::format::short_date_raw(c.date_service_start);
        if c.date_service_end > c.date_service_start {
            eob.date_service += &format!(" to {}", crate::format::short_date_raw(c.date_service_end));
        }
        eob.claim_identifier = c.claim_tracking_number.clone();
        eob.payor_control_num = c.payer_control_number.clone();
        eob.status = c.status_code_descript.clone();
        eob.claim_fee = f2(c.claim_fee);
        eob.ins_paid = f2(c.ins_paid);
        eob.ins_paid_calc = f2(c.claim_fee - adj_sum - proc_adj_sum);
        eob.pat_resp = f2(c.patient_resp_amt);
        if c.date_payer_received.year() > 1880 {
            eob.date_payer_received = crate::format::short_date_raw(c.date_payer_received);
        }
        Ok(eob)
    }

    /// Etrans835Attaches.DeleteMany for one claim of the ERA, then a new attach (CreateForClaim when forced).
    pub(crate) fn era_attach(&mut self, v: &mut EraView, i: usize, claim_num: i64, force: bool) -> Result<()> {
        let seg = v.era.claims[i].clp_segment_index as i32;
        if !force && v.attaches.iter().any(|a| a.a.claim_num == claim_num && a.a.etrans_num == v.era.etrans_num && a.a.clp_segment_index == seg) {
            return Ok(());
        }
        self.db.execute(&format!("DELETE FROM etrans835attach WHERE EtransNum IN ({}) AND ClpSegmentIndex={seg}", v.era.etrans_num), ())?;
        let mut a = Etrans835Attach { etrans_num: v.era.etrans_num, claim_num, clp_segment_index: seg, ..Default::default() };
        self.db.insert(&mut a)?;
        v.era.claims[i].claim_num = claim_num;
        v.era.claims[i].is_attached_to_claim = true;
        Ok(())
    }

    /// Detach (DetachClaimHelper for each row): the claim is detached by hand (an attach to claim 0).
    pub fn era_detach_rows(&mut self, v: &mut EraView, rows: &[usize]) -> Result<()> {
        for &i in rows {
            let seg = v.era.claims[i].clp_segment_index as i32;
            self.db.execute(&format!("DELETE FROM etrans835attach WHERE EtransNum IN ({}) AND ClpSegmentIndex={seg}", v.era.etrans_num), ())?;
            let mut a = Etrans835Attach { etrans_num: v.era.etrans_num, claim_num: 0, clp_segment_index: seg, ..Default::default() };
            self.db.insert(&mut a)?;
            v.era.claims[i].is_attached_to_claim = true;
            v.era.claims[i].claim_num = 0;
            let (a, c) = self.era_refresh(&v.era)?;
            v.attaches = a;
            v.cps = c;
        }
        Ok(())
    }

    /// butDetachClaim_Click's checks and warning (the caller asks OK/Cancel when there is a warning).
    pub fn era_detach_warning(&mut self, v: &EraView, rows: &[usize]) -> Result<Option<String>> {
        if rows.is_empty() {
            return crate::fail("Please select a claim from the claims paid grid and try again.");
        }
        let attached: Vec<i64> = rows.iter().map(|&i| &v.era.claims[i]).filter(|c| c.is_attached_to_claim && c.claim_num != 0).map(|c| c.claim_num).collect();
        let claim_nums: Vec<i64> = v.era.claims.iter().map(|c| c.claim_num).filter(|n| *n != 0).collect();
        let received: Vec<i64> = if claim_nums.is_empty() {
            vec![]
        } else {
            self.db
                .rows(&format!("SELECT ClaimNum FROM claim WHERE ClaimNum IN ({}) AND ClaimStatus='R'", claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")), ())?
                .into_iter()
                .map(|r| r[0].as_i64())
                .collect()
        };
        let mut w = String::new();
        if attached.iter().any(|n| received.contains(n)) {
            w += "You have selected some claims which are already received.\r\nDetaching these will not reverse any payment information.\r\n";
        }
        if rows.len() > 1 {
            w += "All selected claims will be immediately detached from this ERA even if you click Cancel when you leave the ERA window.\r\n";
        }
        if w.is_empty() {
            return Ok(None);
        }
        w += "Click OK to continue, or click Cancel to leave claims attached.\r\n";
        Ok(Some(w))
    }

    /// Find Claim Match on manually detached rows. Errors carry 24.3's messages.
    pub fn era_find_claim_match(&mut self, v: &mut EraView, rows: &[usize]) -> Result<()> {
        if rows.iter().any(|&i| v.era.claims[i].is_attached_to_claim && v.era.claims[i].claim_num != 0) {
            return crate::fail("Only manually detached rows can be selected.");
        }
        if rows.is_empty() {
            return crate::fail("Select at least one manually detached row and try again.");
        }
        let matches = v.era.claim_matches(rows);
        if let Some(nums) = self.claims_from_x12(&matches)? {
            for (k, &i) in rows.iter().enumerate() {
                v.era.claims[i].claim_num = nums[k];
                v.era.claims[i].is_attached_to_claim = false;
            }
            for (k, &i) in rows.iter().enumerate() {
                self.era_attach(v, i, nums[k], true)?;
            }
            let (a, c) = self.era_refresh(&v.era)?;
            v.attaches = a;
            v.cps = c;
        }
        Ok(())
    }

    /// Save and the window closing: the note, AckCode Recd when every claim is processed or detached, the list row
    /// upserted, aging when AgingCalculateOnBatchClaimReceipt is on, the audit entry.
    pub fn era_view_close(&mut self, v: &mut EraView) -> Result<()> {
        if self.db.pref("AgingCalculateOnBatchClaimReceipt")?.as_deref() == Some("1") {
            let claim_nums: Vec<i64> = v.attaches.iter().map(|a| a.a.claim_num).collect();
            if !claim_nums.is_empty() {
                let list = claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
                let guars: Vec<i64> = self
                    .db
                    .rows(&format!("SELECT DISTINCT patient.Guarantor FROM claim INNER JOIN patient ON patient.PatNum=claim.PatNum WHERE claim.ClaimNum IN ({list})"), ())?
                    .into_iter()
                    .map(|r| r[0].as_i64())
                    .collect();
                for g in guars {
                    self.compute_aging(g)?;
                }
            }
        }
        self.era_view_closing(v)
    }

    /// FormEtrans835Edit_FormClosing (also after Cancel).
    pub fn era_view_closing(&mut self, v: &mut EraView) -> Result<()> {
        let received = (0..v.era.claims.len()).all(|i| !v.recd(i).is_empty());
        let old = v.etrans.clone();
        v.etrans.note = v.note.clone();
        v.etrans.ack_code = if received { "Recd".into() } else { String::new() };
        self.db.update(&v.etrans, &old)?;
        self.era_upsert_etrans835(v.etrans.etrans_num, &v.era, None)?;
        let text = format!(
            "ERA edit window closed for eTrans number: {}, Carrier: {}, Amount: {}, Date: {}.",
            v.etrans.etrans_num,
            v.era.payer_name,
            v.era.ins_paid,
            dt_text(v.etrans.date_time_trans)
        );
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, EnumPermType::InsPayCreate, 0, &text, 0)
    }

    /// EtransL.TryDeleteEra's check.
    pub fn era_delete_check(&mut self, v: &EraView) -> Result<()> {
        let st = self.era_status(&v.era)?;
        if st == X835Status::FinalizedAllDetached || st == X835Status::Unprocessed {
            return Ok(());
        }
        crate::fail("You cannot delete an ERA with received claims attached.  Manually change status of attached claims before trying again.")
    }

    /// Etranss.Delete835 after "You are about to delete this ERA. Continue?".
    pub fn era_delete(&mut self, v: &EraView) -> Result<()> {
        let n = v.etrans.etrans_num;
        if v.etrans.etrans_message_text_num != 0 {
            self.db.execute(
                &format!(
                    "DELETE etransmessagetext FROM etransmessagetext LEFT JOIN etrans ON etrans.EtransMessageTextNum=etransmessagetext.EtransMessageTextNum AND etrans.EtransNum!={n} WHERE etransmessagetext.EtransMessageTextNum={} AND etrans.EtransNum IS NULL",
                    v.etrans.etrans_message_text_num
                ),
                (),
            )?;
        }
        self.db.execute("DELETE FROM etrans WHERE EtransNum=?", (n,))?;
        self.db.execute(&format!("DELETE FROM etrans835attach WHERE EtransNum IN ({n})"), ())?;
        Ok(())
    }

    /// Carrier.GetEraAutomationMode for each carrier and Etranss.IsEtransAutomatable.
    fn era_automatable(&mut self, carrier_nums: &[i64], payer_name: &str, fully: bool) -> Result<bool> {
        let global = self.db.pref("EraAutomationBehavior")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        let allowed = |m: i64| m == 3 || (!fully && m == 2);
        let mode = |o: i64| if o == 0 { global } else { o };
        if !carrier_nums.is_empty() {
            let list = carrier_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            let modes: Vec<i64> = self.db.rows(&format!("SELECT EraAutomationOverride FROM carrier WHERE CarrierNum IN ({list})"), ())?.into_iter().map(|r| r[0].as_i64()).collect();
            return Ok(modes.into_iter().any(|o| allowed(mode(o))));
        }
        let modes: Vec<i64> = self
            .db
            .rows("SELECT EraAutomationOverride FROM carrier WHERE UPPER(CarrierName)=UPPER(?) AND IsHidden=0", (payer_name.to_string(),))?
            .into_iter()
            .map(|r| r[0].as_i64())
            .collect();
        if modes.is_empty() {
            return Ok(allowed(global));
        }
        Ok(modes.into_iter().any(|o| allowed(mode(o))))
    }

    /// Etranss.ProcessIncomingReport for an imported report: the raw text saved, then by type an 835 (one etrans per
    /// EOB, claims matched and attached, acks set on the claims sent), an interchange ack, or a text report.
    pub fn era_process_incoming_report(&mut self, when: NaiveDateTime, hq_clearinghouse_num: i64, text: &str) -> Result<()> {
        let mut mt = EtransMessageText { message_text: text.to_string(), ..Default::default() };
        let base = Etrans { date_time_trans: when, clearing_house_num: hq_clearinghouse_num, user_num: self.user.user_num, ..Default::default() };
        let x = X12::to_x12(text);
        // Decide the kind before anything is written, so that what is not built writes nothing.
        enum Kind {
            Text,
            Ack,
            /// 997 or 999: the type, batch number, batch ack, and (trans num, ack) for a partial batch.
            FuncAck(EtransType, i32, String, Vec<(i32, String)>),
            Era(Vec<(Etrans, Era)>),
            S277(crate::x277::X277),
        }
        let kind: Result<Kind> = (|| Ok(match &x {
            None => Kind::Text,
            Some(x) if x.is_ack_interchange() => Kind::Ack,
            Some(x) => {
                let first_header = |x: &X12| -> std::result::Result<String, String> {
                    let g = &x.groups[0];
                    let t = g.trans.as_ref().ok_or("Object reference not set to an instance of an object.")?;
                    Ok(t.first().ok_or("Index was out of range.")?.header.get(1).to_string())
                };
                let fg1 = x.groups.len() == 1;
                let h = if fg1 { first_header(x).map_err(crate::Error)? } else { String::new() };
                if h == "997" || h == "999" {
                    let (ty, ak5) = if h == "997" { (EtransType::Acknowledge_997, "AK5") } else { (EtransType::Acknowledge_999, "IK5") };
                    let tr = &x.groups[0].trans.as_ref().unwrap();
                    let segs = tr[0].segs.as_deref();
                    let seg_by = |id: &str| -> std::result::Result<Option<&Seg>, String> { Ok(segs.ok_or("Object reference not set to an instance of an object.")?.iter().find(|s| s.id == id)) };
                    let batch = if tr.len() != 1 { 0 } else { seg_by("AK1").map_err(crate::Error)?.map_or(0, |s| pin_long(s.get(2)).unwrap_or(0) as i32) };
                    let batch_ack = if tr.len() != 1 {
                        String::new()
                    } else {
                        match seg_by("AK9").map_err(crate::Error)? {
                            None => String::new(),
                            Some(s) => match s.get(1) {
                                "A" | "E" => "A".into(),
                                "P" => "P".into(),
                                _ => "R".into(),
                            },
                        }
                    };
                    let mut per = vec![];
                    if batch_ack != "A" && batch_ack != "R" {
                        let segs = segs.ok_or_else(|| crate::Error("Object reference not set to an instance of an object.".into()))?;
                        let nums: Vec<i32> = segs.iter().filter(|s| s.id == "AK2").map(|s| pin_long(s.get(2)).unwrap_or(0) as i32).filter(|n| *n != 0).collect();
                        for n in nums {
                            let mut found = false;
                            let mut ack = String::new();
                            for s in segs {
                                if found {
                                    if s.id != ak5 {
                                        continue;
                                    }
                                    ack = if matches!(s.get(1), "A" | "E") { "A".into() } else { "R".into() };
                                    break;
                                }
                                if s.id == "AK2" && pin_long(s.get(2)).unwrap_or(0) as i32 == n {
                                    found = true;
                                }
                            }
                            per.push((n, ack));
                        }
                    }
                    Kind::FuncAck(ty, batch, batch_ack, per)
                } else if crate::x277::is_277(x) {
                    Kind::S277(crate::x277::X277::from_x12(x).map_err(crate::Error)?)
                } else if x.is_835() {
                    let mut list = vec![];
                    for id in x.tran_set_ids() {
                        let mut et = base.clone();
                        et.etype = EtransType::ERA_835;
                        et.tran_set_id835 = id.clone();
                        let era = self.era_load(x, &id, &et, None)?;
                        et.carrier_name_raw = era.payer_name.clone();
                        let mut names: Vec<String> = vec![];
                        for c in &era.claims {
                            let n = c.patient_name.to_string_id(false);
                            if !names.contains(&n) {
                                names.push(n);
                            }
                        }
                        et.patient_name_raw = if names.len() == 1 { names[0].clone() } else { format!("({} patients)", names.len()) };
                        list.push((et, era));
                    }
                    Kind::Era(list)
                } else {
                    Kind::Text
                }
            }
        }))();
        // 24.3 saves the raw text first, so a report that fails to parse leaves it behind; refusals here write nothing.
        let kind = match kind {
            Ok(k) => k,
            Err(e) if e.0.contains("not built") => return Err(e),
            Err(e) => {
                self.db.insert(&mut mt)?;
                return Err(e);
            }
        };
        self.db.insert(&mut mt)?;
        let mut base = base;
        base.etrans_message_text_num = mt.etrans_message_text_num;
        match kind {
            Kind::Text => {
                let mut et = base;
                et.etype = EtransType::TextReport;
                self.db.insert(&mut et)?;
            }
            Kind::Ack => {
                let mut et = base;
                et.etype = EtransType::Ack_Interchange;
                self.db.insert(&mut et)?;
            }
            Kind::FuncAck(ty, batch, batch_ack, per) => {
                let mut et = base;
                et.etype = ty;
                et.batch_number = batch;
                self.db.insert(&mut et)?;
                let fmt = |d: NaiveDateTime| d.format("'%Y-%m-%d %H:%M:%S'").to_string();
                let window = format!(" AND ClearinghouseNum={hq_clearinghouse_num} AND DateTimeTrans > {} AND DateTimeTrans < {} AND AckEtransNum=0", fmt(when - chrono::Duration::days(14)), fmt(when + chrono::Duration::days(1)));
                if batch_ack == "A" || batch_ack == "R" {
                    self.db.execute(&format!("UPDATE etrans SET AckCode='{batch_ack}', AckEtransNum={} WHERE BatchNumber={batch}{window}", et.etrans_num), ())?;
                } else {
                    for (n, ack) in per {
                        if ack == "A" || ack == "R" {
                            self.db.execute(&format!("UPDATE etrans SET AckCode='{ack}', AckEtransNum={} WHERE BatchNumber={batch} AND TransSetNum={n}{window}", et.etrans_num), ())?;
                        }
                    }
                }
            }
            Kind::S277(x277) => {
                let mut et = base;
                et.etype = EtransType::StatusNotify_277;
                self.db.insert(&mut et)?;
                // One update per ack code for the claims matched, in the order the codes first appear.
                let mut by_ack: Vec<(String, Vec<ClaimMatch>)> = vec![];
                for id in x277.tracking_numbers().map_err(crate::Error)? {
                    let info = x277.claim_info(&id).map_err(crate::Error)?;
                    let date = |t: &str| NaiveDate::parse_from_str(t, "%m/%d/%Y").unwrap_or(MIN_DATE);
                    // 24.3 reads the last name (0) into the first name and the first name (1) into the last name.
                    let m = ClaimMatch {
                        claim_identifier: id.clone(),
                        pat_fname: info[0].clone(),
                        pat_lname: info[1].clone(),
                        date_service_start: date(&info[6]),
                        date_service_end: date(&info[7]),
                        claim_fee: info[9].trim().replace(',', "").parse::<f64>().unwrap_or(0.0),
                        subscriber_id: info[10].clone(),
                        etrans_num: et.etrans_num,
                        ..Default::default()
                    };
                    match by_ack.iter_mut().find(|(a, _)| *a == info[3]) {
                        Some((_, l)) => l.push(m),
                        None => by_ack.push((info[3].clone(), vec![m])),
                    }
                }
                let fmt = |d: NaiveDateTime| d.format("'%Y-%m-%d %H:%M:%S'").to_string();
                for (ack, list) in by_ack {
                    let Some(nums) = self.claims_from_x12(&list)? else { continue };
                    let nums: Vec<String> = nums.into_iter().filter(|n| *n != 0).map(|n| n.to_string()).collect();
                    if nums.is_empty() {
                        continue;
                    }
                    self.db.execute(
                        &format!(
                            "UPDATE etrans SET AckCode='{}', AckEtransNum={} WHERE EType IN ({},{})  AND ClaimNum IN({}) AND ClearinghouseNum={} AND DateTimeTrans > {} AND DateTimeTrans < {}",
                            ack,
                            et.etrans_num,
                            EtransType::ClaimSent.0,
                            EtransType::Claim_Ren.0,
                            nums.join(","),
                            hq_clearinghouse_num,
                            fmt(when - chrono::Duration::days(14)),
                            fmt(when + chrono::Duration::days(1))
                        ),
                        (),
                    )?;
                }
            }
            Kind::Era(list) => {
                let mut to_process: Vec<i64> = vec![];
                for (mut et, mut era) in list {
                    et.etrans_message_text_num = mt.etrans_message_text_num;
                    self.db.insert(&mut et)?;
                    era.etrans_num = et.etrans_num;
                    let nums: Vec<i64> = era.claims.iter().map(|c| c.claim_num).filter(|n| *n != 0).collect();
                    if !nums.is_empty() {
                        for i in 0..era.claims.len() {
                            let n = era.claims[i].claim_num;
                            if n == 0 {
                                continue;
                            }
                            let seg = era.claims[i].clp_segment_index as i32;
                            self.db.execute(&format!("DELETE FROM etrans835attach WHERE EtransNum IN ({}) AND ClpSegmentIndex={seg}", et.etrans_num), ())?;
                            let mut a = Etrans835Attach { etrans_num: et.etrans_num, claim_num: n, clp_segment_index: seg, ..Default::default() };
                            self.db.insert(&mut a)?;
                        }
                        let fmt = |d: NaiveDateTime| d.format("'%Y-%m-%d %H:%M:%S'").to_string();
                        self.db.execute(
                            &format!(
                                "UPDATE etrans SET AckCode='A', AckEtransNum={} WHERE EType IN (0,3)  AND ClaimNum IN({}) AND ClearinghouseNum={} AND DateTimeTrans > {} AND DateTimeTrans < {}",
                                et.etrans_num,
                                nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","),
                                hq_clearinghouse_num,
                                fmt(when - chrono::Duration::days(14)),
                                fmt(when + chrono::Duration::days(1))
                            ),
                            (),
                        )?;
                    }
                    // IsEtransAutomatable(fully automatic) for the carriers of the claims matched.
                    let carriers: Vec<i64> = if nums.is_empty() {
                        vec![]
                    } else {
                        let l = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
                        self.db
                            .rows(&format!("SELECT DISTINCT insplan.CarrierNum FROM claim INNER JOIN insplan ON insplan.PlanNum=claim.PlanNum WHERE claim.ClaimNum IN ({l})"), ())?
                            .into_iter()
                            .map(|r| r[0].as_i64())
                            .collect()
                    };
                    if self.era_automatable(&carriers, &era.payer_name, true)? {
                        to_process.push(et.etrans_num);
                    }
                }
                if !to_process.is_empty() {
                    self.era_auto_process_imported(&to_process)?;
                }
            }
        }
        Ok(())
    }

    /// Clearinghouses.ImportReportFiles: every file in the clearinghouse's report folder moved to Archive_<year> and
    /// imported. Returns 24.3's error text ("" when all went well).
    pub fn era_import_report_files(&mut self, hq_clearinghouse_num: i64) -> Result<String> {
        let Some(hq) = self.db.select_one::<Clearinghouse>(hq_clearinghouse_num)? else { return crate::fail("Error. Could not locate Clearinghouse.") };
        let ch = self.clearinghouse_override(&hq, 0)?;
        let dir = std::path::Path::new(&ch.response_path);
        if ch.response_path.is_empty() || !dir.is_dir() {
            return Ok(format!(
                "Report directory does not exist: {}\r\nGo to Setup, Family/Insurance, Clearinghouses, and double-click the desired clearinghouse to update the path.",
                ch.response_path
            ));
        }
        if ch.eformat == ElectronicClaimFormat::Canadian || ch.eformat == ElectronicClaimFormat::Ramq {
            return Ok(String::new());
        }
        let year = chrono::Local::now().year();
        let archive = dir.join(format!("Archive_{year}"));
        let mut files: Vec<std::path::PathBuf> = match std::fs::read_dir(dir) {
            Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_file()).collect(),
            Err(_) => return Ok("Access to the Report Path is denied.  Try running as administrator or contact your network administrator.".into()),
        };
        files.sort();
        if std::fs::create_dir_all(&archive).is_err() {
            return Ok("Access to the Report Path is denied.  Try running as administrator or contact your network administrator.".into());
        }
        let (mut failed_move, mut failed_import) = (vec![], vec![]);
        for src in files {
            let dest = archive.join(src.file_name().unwrap_or_default());
            if dest.exists() || std::fs::rename(&src, &dest).is_err() {
                failed_move.push(src.display().to_string());
                continue;
            }
            let created = std::fs::metadata(&dest).and_then(|m| m.created()).ok().map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local()).unwrap_or_else(|| chrono::Local::now().naive_local());
            let text = match std::fs::read(&dest) {
                Ok(b) => String::from_utf8_lossy(&b).into_owned(),
                Err(_) => String::new(),
            };
            if let Err(e) = self.era_process_incoming_report(created, ch.hq_clearinghouse_num, &text) {
                failed_import.push(format!("{} ({})", src.display(), e.0));
                let _ = std::fs::rename(&dest, &src);
            }
        }
        let mut msg = String::new();
        if !failed_move.is_empty() {
            msg = format!("Failed to move the following files to archive folder due to permission issues or duplicate file names:\r\n{}", failed_move.join(",\r\n"));
        }
        if !failed_import.is_empty() {
            msg += &format!("\r\n\r\nFailed to process following files due to malformed data:\r\n{}", failed_import.join(",\r\n"));
        }
        Ok(msg)
    }
}

/// X835.GetStatus with what it reads: the claims attached (number, status), the claims with a finalized payment,
/// the claimprocs and attaches.
fn era_status_from(era: &Era, claims: &[(i64, String)], paid_claims: &[i64], cps: &[ShortClaimProc], attaches: &[Attach]) -> X835Status {
    let key = |c: &EraClaim| -> i64 {
        match c.claim_status() {
            EraClaimStatus::NotMatched => -1,
            EraClaimStatus::ManuallyDetached => 0,
            EraClaimStatus::Attached => c.claim_num,
        }
    };
    let (mut processed, mut with_pay, mut other, mut detached) = (0usize, 0usize, 0usize, 0usize);
    for c in &era.claims {
        // The short claim: None (not matched or not found), Some((0,"")) (detached by hand), or the claim.
        let short: Option<(i64, String)> = match c.claim_status() {
            EraClaimStatus::NotMatched => None,
            EraClaimStatus::ManuallyDetached => Some((0, String::new())),
            EraClaimStatus::Attached => claims.iter().find(|x| x.0 == c.claim_num).cloned(),
        };
        let claim_num = short.as_ref().map_or(-1, |s| s.0);
        let has_payment = paid_claims.contains(&claim_num);
        match &short {
            Some((0, _)) => {
                detached += 1;
                continue;
            }
            Some((n, st)) if *n != 0 && st == "R" => {
                if let Some(first) = era.claims.iter().position(|x| key(x) == claim_num) {
                    if era.is_processed(first, cps, attaches) {
                        processed += 1;
                        if has_payment || era.claims[first].is_preauth {
                            with_pay += 1;
                        }
                        continue;
                    }
                }
            }
            _ => {}
        }
        other += 1;
    }
    let n = era.claims.len() - detached;
    if processed == n {
        if with_pay == n {
            if detached > 0 {
                if detached == era.claims.len() {
                    return X835Status::FinalizedAllDetached;
                }
                return X835Status::FinalizedSomeDetached;
            }
            return X835Status::Finalized;
        }
        return X835Status::NotFinalized;
    }
    if other == n {
        return X835Status::Unprocessed;
    }
    if processed > 0 {
        return X835Status::Partial;
    }
    X835Status::None
}

impl Session {
    /// Manage > ERAs (butEras_Click): InsPayCreate.
    pub fn era_window_open(&mut self) -> Result<()> {
        self.require(EnumPermType::InsPayCreate)
    }
}
