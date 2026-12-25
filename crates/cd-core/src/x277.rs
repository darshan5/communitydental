//! The X12 277 claim status report (X277): who sent it, its dates, and each claim's status, as 24.3 reads them. Read
//! when a 277 is imported (each claim matched, its ack set on the claim sent) and in the claim status window.
use crate::x835::{pin_long, Seg, X12};
use cd_model::table::MIN_DATE;
use chrono::NaiveDate;

const OUT_OF_RANGE: &str = "Index was out of range. Must be non-negative and less than the size of the collection.\r\nParameter name: index";
const SUBSTRING: &str = "Index and length must refer to a location within the string.\r\nParameter name: length";

/// X277.Is277: exactly one functional group, of type HN.
pub fn is_277(x: &X12) -> bool {
    x.groups.len() == 1 && x.groups[0].header.get(1) == "HN"
}

/// A parsed 277.
#[derive(Clone, Debug, Default)]
pub struct X277 {
    segs: Vec<Seg>,
    info_source: Option<usize>,
    patient_nm1: Vec<usize>,
    trn: Vec<usize>,
}

fn seg<'a>(segs: &'a [Seg], i: usize) -> Result<&'a Seg, String> {
    segs.get(i).ok_or_else(|| OUT_OF_RANGE.to_string())
}

/// String.Substring(start, len) over UTF-16 units, throwing when out of range.
fn substring(s: &str, start: usize, len: usize) -> Result<String, String> {
    let u: Vec<u16> = s.encode_utf16().collect();
    if start + len > u.len() {
        return Err(SUBSTRING.into());
    }
    Ok(String::from_utf16_lossy(&u[start..start + len]))
}

/// new DateTime(PIn.Int(yyyy), PIn.Int(MM), PIn.Int(dd)) from text at the given offset.
fn ymd(s: &str, at: usize) -> Result<NaiveDate, String> {
    let y = pin_long(&substring(s, at, 4)?)?;
    let m = pin_long(&substring(s, at + 4, 2)?)?;
    let d = pin_long(&substring(s, at + 6, 2)?)?;
    let bad = || "Year, Month, and Day parameters describe an un-representable DateTime.".to_string();
    if !(1..=9999).contains(&y) || !(1..=12).contains(&m) {
        return Err(bad());
    }
    NaiveDate::from_ymd_opt(y as i32, m as u32, d as u32).ok_or_else(bad)
}

impl X277 {
    /// new X277(messageText): the first transaction's segments, walked as 24.3 walks them (it throws where a required
    /// segment is missing).
    pub fn parse(text: &str) -> Result<X277, String> {
        let x = X12::parse(text)?;
        Self::from_x12(&x)
    }

    pub fn from_x12(x: &X12) -> Result<X277, String> {
        let g = x.groups.first().ok_or_else(|| OUT_OF_RANGE.to_string())?;
        let t = g.trans.as_ref().ok_or("Object reference not set to an instance of an object.")?;
        let segs = t.first().ok_or_else(|| OUT_OF_RANGE.to_string())?.segs.clone().ok_or("Object reference not set to an instance of an object.")?;
        let mut r = X277 { segs: vec![], info_source: None, patient_nm1: vec![], trn: vec![] };
        let n = segs.len();
        let mut i = 0usize;
        while i < n {
            let s = &segs[i];
            if s.id == "NM1" {
                let code = s.get(1);
                if code == "AY" || code == "PR" {
                    r.info_source = Some(i);
                    i += 4;
                } else if code == "41" {
                    i += 3;
                    let mut s = seg(&segs, i)?;
                    while s.id == "STC" {
                        i += 1;
                        s = seg(&segs, i)?;
                    }
                    i += 4;
                } else if code == "QC" {
                    r.patient_nm1.push(i);
                    loop {
                        i += 1;
                        r.trn.push(i);
                        i += 1;
                        let mut s = seg(&segs, i)?;
                        while s.id == "STC" {
                            i += 1;
                            if i >= n {
                                r.segs = segs;
                                return Ok(r);
                            }
                            s = &segs[i];
                        }
                        let mut j = 0;
                        while j < 3 && s.id == "REF" {
                            i += 1;
                            if i >= n {
                                r.segs = segs;
                                return Ok(r);
                            }
                            s = &segs[i];
                            j += 1;
                        }
                        if s.id == "DTP" {
                            i += 1;
                            if i >= n {
                                r.segs = segs;
                                return Ok(r);
                            }
                            s = &segs[i];
                        }
                        if s.id != "TRN" {
                            break;
                        }
                    }
                }
            }
            i += 1;
        }
        r.segs = segs;
        Ok(r)
    }

    /// GetInformationSourceType: Clearinghouse for AY, Payor otherwise, blank without one.
    pub fn info_source_type(&self) -> String {
        match self.info_source {
            Some(i) if self.segs[i].get(1) == "AY" => "Clearinghouse".into(),
            Some(_) => "Payor".into(),
            None => String::new(),
        }
    }

    pub fn info_source_name(&self) -> String {
        self.info_source.map_or(String::new(), |i| self.segs[i].get(3).to_string())
    }

    fn info_date(&self, off: usize) -> NaiveDate {
        let Some(i) = self.info_source else { return MIN_DATE };
        let Some(s) = self.segs.get(i + off) else { return MIN_DATE };
        ymd(s.get(3), 0).unwrap_or(MIN_DATE)
    }

    /// GetInformationSourceReceiptDate (the DTP two segments after the source's NM1).
    pub fn receipt_date(&self) -> NaiveDate {
        self.info_date(2)
    }

    /// GetInformationSourceProcessDate.
    pub fn process_date(&self) -> NaiveDate {
        self.info_date(3)
    }

    /// GetClaimTrackingNumbers: TRN02 of each claim, in order.
    pub fn tracking_numbers(&self) -> Result<Vec<String>, String> {
        self.trn.iter().map(|&i| seg(&self.segs, i).map(|s| s.get(2).to_string())).collect()
    }

    /// GetClaimInfo: 0 last name, 1 first name, 2 middle name, 3 status (A, R or blank), 4 payor's claim control
    /// number, 5 institutional type of bill, 6 service start, 7 service end, 8 reason, 9 amount, 10 subscriber ID.
    /// Throws where 24.3 throws (a missing segment or a bad date).
    pub fn claim_info(&self, tracking: &str) -> Result<[String; 11], String> {
        let mut r: [String; 11] = Default::default();
        let segs = &self.segs;
        for &t in &self.trn {
            let mut n = t;
            let s = seg(segs, n)?;
            if s.get(2) != tracking {
                continue;
            }
            let last = *self.patient_nm1.last().ok_or_else(|| OUT_OF_RANGE.to_string())?;
            let mut nm1 = last;
            for j in 0..self.patient_nm1.len().saturating_sub(1) {
                if n > self.patient_nm1[j] && n < self.patient_nm1[j + 1] {
                    nm1 = self.patient_nm1[j];
                    break;
                }
            }
            let s = seg(segs, nm1)?;
            r[0] = s.get(3).to_string();
            r[1] = s.get(4).to_string();
            r[2] = s.get(5).to_string();
            r[10] = s.get(9).to_string();
            n += 1;
            let s = seg(segs, n)?;
            let stc01: Vec<String> = s.get(1).split(s.sub_sep()).map(|x| x.to_string()).collect();
            r[3] = code_507(&stc01[0]).to_string();
            if stc01.len() > 1 {
                r[8] = crate::x277_codes::code_508(&stc01[1]);
            }
            r[9] = s.get(4).to_string();
            n += 1;
            if n >= segs.len() {
                return Ok(r);
            }
            let mut s = &segs[n];
            while s.id == "STC" {
                n += 1;
                s = seg(segs, n)?;
            }
            while s.id == "REF" {
                match s.get(1) {
                    "1K" => r[4] = s.get(2).to_string(),
                    "BLT" => r[5] = s.get(2).to_string(),
                    _ => {}
                }
                n += 1;
                if n >= segs.len() {
                    return Ok(r);
                }
                s = &segs[n];
            }
            if s.id == "DTP" {
                let d = s.get(3);
                r[6] = crate::format::short_date_raw(ymd(d, 0)?);
                r[7] = r[6].clone();
                if d.encode_utf16().count() == 17 {
                    r[7] = crate::format::short_date_raw(ymd(d, 9)?);
                }
            }
        }
        Ok(r)
    }
}

/// GetStringForExternalSourceCode507: the claim status category as an ack code.
pub fn code_507(code: &str) -> &'static str {
    match code {
        "A0" | "A1" | "A2" | "A5" => "A",
        "A3" | "A4" | "A6" | "A7" | "A8" => "R",
        "P0" | "P1" | "P2" | "P3" | "P4" | "P5" => "",
        "F0" | "F1" | "F2" | "F3" | "F3F" | "F3N" | "F4" => "A",
        "R0" | "R1" | "R3" | "R4" | "R5" | "R6" | "R7" | "R8" | "R9" | "R10" | "R11" | "R12" | "R13" | "R14" | "R15" | "R16" | "R17" => "R",
        "E0" | "E1" | "E2" | "E3" | "E4" | "D0" => "R",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "ISA*00*          *00*          *ZZ*810624427      *ZZ*133052274      *060131*0756*^*00501*000000017*0*T*:~GS*HN*810624427*133052274*20060131*0756*17*X*005010X214~ST*277*0002*005010X214~BHT*0085*08*277X2140002*20060201*0405*TH~HL*1**20*1~NM1*AY*2*FIRST CLEARINGHOUSE*****46*CLHR00~TRN*1*200201312005S00002XYZABC~DTP*050*D8*20060131~DTP*009*D8*20060201~HL*2*1*21*1~NM1*41*2*XYZ SERVICE*****46*X67E~TRN*2*0000~STC*A1:19:PR*20060201*WQ*365.5~QTY*90*1~AMT*YU*200~HL*3*2*19*1~NM1*85*2*PROVIDER GROUP*****XX*1234567890~TRN*1*0~HL*4*3*PT~NM1*QC*1*JONES*MARY****MI*4444444444~TRN*2*JONES44444~STC*A3:116*20060321*U*100~DTP*472*D8*20060311~HL*5*3*PT~NM1*QC*1*MILLS*HALEY****MI*6666666666~TRN*2*MILLS66666~STC*A2:20:PR*20060321*WQ*50~REF*1K*200216359807X~DTP*472*RD8*20060305-20060307~SE*25*0002~GE*1*17~IEA*1*000000017~";

    #[test]
    fn reads_the_claims() {
        let x = X277::parse(SAMPLE).unwrap();
        assert_eq!(x.info_source_type(), "Clearinghouse");
        assert_eq!(x.info_source_name(), "FIRST CLEARINGHOUSE");
        assert_eq!(crate::format::short_date_raw(x.receipt_date()), "1/31/2006");
        assert_eq!(x.tracking_numbers().unwrap(), vec!["JONES44444", "MILLS66666"]);
        let a = x.claim_info("JONES44444").unwrap();
        assert_eq!((a[0].as_str(), a[3].as_str(), a[6].as_str(), a[9].as_str()), ("JONES", "R", "3/11/2006", "100"));
        let b = x.claim_info("MILLS66666").unwrap();
        assert_eq!((b[3].as_str(), b[4].as_str(), b[6].as_str(), b[7].as_str()), ("A", "200216359807X", "3/5/2006", "3/7/2006"));
    }
}
