//! Printing claims on claim forms (24.3's FormClaimPrint): every claim form field filled from the claim, a page for
//! each set of procedure lines the form holds, the pages drawn for the printer or a PDF, and what printing writes.
pub mod netfmt;

use crate::sheets_print::{Doc, Op, Page, TextRun};
use crate::{fail, Result, Session};
use cd_model::*;
use std::collections::HashMap;

/// A claim form with its items, as 24.3's claim form cache gives it (items with a picture first).
#[derive(Clone, Debug, Default)]
pub struct Form {
    pub form: ClaimForm,
    pub items: Vec<ClaimFormItem>,
}

/// What a claim's fields are filled from (TryFillDisplayStrings' lookups).
pub struct Prepared {
    pub form: Form,
    blank: bool,
    claim: Claim,
    pat: Patient,
    subscriber: Patient,
    other_subscriber: Patient,
    sub: InsSub,
    sub2: InsSub,
    plan: InsPlan,
    plan2: InsPlan,
    carrier: Carrier,
    carrier2: Carrier,
    clinic: Option<Clinic>,
    referral: Option<Referral>,
    procs: Vec<Procedure>,
    /// The claim's lines: its procedures (not payments), each once, by line number, supplementals last.
    pub claim_procs: Vec<ClaimProc>,
    claim_procs_for_claim: Vec<ClaimProc>,
    claim_procs_for_pat: Vec<ClaimProc>,
    pat_plans: Vec<PatPlan>,
    plans: Vec<InsPlan>,
    missing_teeth: Vec<String>,
    diagnoses: [String; 4],
    all_diagnoses: Vec<String>,
    dx_versions: Vec<u8>,
    date_signature: chrono::NaiveDate,
    prov_treat: Provider,
    prov_bill: Provider,
    prov_clinic_treat: Option<ProviderClinic>,
    prov_clinic_bill: Option<ProviderClinic>,
    providers: Vec<Provider>,
    prov_idents: Vec<ProviderIdent>,
    codes: HashMap<i64, ProcedureCode>,
    filing_codes: Vec<InsFilingCode>,
    specialties: Vec<Def>,
    employer_name: String,
    employers: Vec<Employer>,
    prefs: HashMap<String, String>,
    assign_ben_clinic_pref: bool,
    srp_codes: Vec<i64>,
    val_codes: Vec<ClaimValCodeLog>,
    val_amount_23: f64,
    cond_codes: Option<ClaimCondCodeLog>,
    insured_name: String,
}

/// The fields whose text 24.3 ends at the item's position instead of starting there.
const RIGHT_ALIGNED: &[&str] = &[
    "P1Fee", "P2Fee", "P3Fee", "P4Fee", "P5Fee", "P6Fee", "P7Fee", "P8Fee", "P9Fee", "P10Fee", "P11Fee", "P12Fee", "P13Fee", "P14Fee", "P15Fee", "P1Lab",
    "P2Lab", "P3Lab", "P4Lab", "P5Lab", "P6Lab", "P7Lab", "P8Lab", "P9Lab", "P10Lab", "P1FeeMinusLab", "P2FeeMinusLab", "P3FeeMinusLab", "P4FeeMinusLab",
    "P5FeeMinusLab", "P6FeeMinusLab", "P7FeeMinusLab", "P8FeeMinusLab", "P9FeeMinusLab", "P10FeeMinusLab", "TotalFee", "MedInsAAmtDue", "MedInsBAmtDue",
    "MedInsCAmtDue", "MedInsAPriorPmt", "MedInsBPriorPmt", "MedInsCPriorPmt", "MedValAmount39a", "MedValAmount39b", "MedValAmount39c", "MedValAmount39d",
    "MedValAmount40a", "MedValAmount40b", "MedValAmount40c", "MedValAmount40d", "MedValAmount41a", "MedValAmount41b", "MedValAmount41c", "MedValAmount41d",
    "ICDindicatorAB", "OutsideLabFee",
];

/// Whether 24.3 right-aligns this field.
pub fn right_aligned(field: &str) -> bool {
    RIGHT_ALIGNED.contains(&field)
}

fn x(b: bool) -> String {
    if b { "X".into() } else { String::new() }
}

/// A date for a field: the short date, or the item's format.
fn fdate(d: chrono::NaiveDate, fmt: &str) -> String {
    if fmt.is_empty() { netfmt::short(d) } else { netfmt::date(d, fmt) }
}

/// An amount for a field: two places, "NoDec" with a space for the point, or the item's format.
fn famount(x: f64, fmt: &str) -> String {
    if fmt.is_empty() {
        netfmt::decimal(x, "F")
    } else if fmt == "NoDec" {
        netfmt::decimal(x, "F").replace('.', " ")
    } else {
        netfmt::decimal(x, fmt)
    }
}

/// The 1500's phone layout: parentheses dropped, gaps for the closing one and the dash.
fn phone_1500(p: &str) -> String {
    p.replace('(', "").replace(')', "    ").replace('-', "  ")
}

/// String.Substring for the ASCII phone numbers these fields cut (10 characters checked first).
fn sub(s: &str, start: usize, len: Option<usize>) -> String {
    let chars: Vec<char> = s.chars().collect();
    let end = len.map_or(chars.len(), |l| (start + l).min(chars.len()));
    chars.get(start..end).map(|c| c.iter().collect()).unwrap_or_default()
}

fn gender_x(g: PatientGender, want: &str) -> bool {
    match want {
        "M" => g == PatientGender::Male,
        "F" => g == PatientGender::Female,
        _ => g == PatientGender::Unknown || g == PatientGender::Other,
    }
}

fn gender_letter(g: PatientGender) -> &'static str {
    if g == PatientGender::Male {
        "M"
    } else if g == PatientGender::Female {
        "F"
    } else {
        "U"
    }
}

fn single(p: PatientPosition) -> bool {
    p == PatientPosition::Single || p == PatientPosition::Child || p == PatientPosition::Widowed
}

fn relat_other(r: Relat) -> bool {
    [Relat::Dependent, Relat::Employee, Relat::HandicapDep, Relat::InjuredPlaintiff, Relat::LifePartner, Relat::SignifOther].contains(&r)
}

/// ClaimFormItem's tooth range list (RemoveToothRangeFormat): "1-3,20" as 1, 2, 3, 20.
fn remove_tooth_range_format(range: &str) -> Vec<String> {
    let mut out = vec![];
    for part in range.split(',') {
        if part.contains('-') {
            let mut a = part.split('-');
            let start = pin_int(a.next().unwrap_or(""));
            let end = pin_int(a.next().unwrap_or(""));
            if end >= start {
                out.extend((start..=end).map(|n| n.to_string()));
            }
        } else if !part.trim().is_empty() {
            out.push(part.to_string());
        }
    }
    out
}

/// PIn.Int: 0 for text that isn't a number.
fn pin_int(s: &str) -> i32 {
    s.trim().parse().unwrap_or(0)
}

/// Int16.TryParse: 0 when it fails.
fn try_i16(s: &str) -> i32 {
    s.trim().parse::<i16>().map(i32::from).unwrap_or(0)
}

impl Prepared {
    fn pref(&self, name: &str) -> String {
        self.prefs.get(name).cloned().unwrap_or_default()
    }
    fn pref_bool(&self, name: &str) -> bool {
        self.pref(name) == "1"
    }
    fn code(&self, num: i64) -> ProcedureCode {
        self.codes.get(&num).cloned().unwrap_or_default()
    }
    fn code_by_str(&self, code: &str) -> ProcedureCode {
        self.codes.values().find(|c| c.proc_code == code).cloned().unwrap_or_default()
    }
    fn proc(&self, num: i64) -> Procedure {
        self.procs.iter().find(|p| p.proc_num == num).cloned().unwrap_or_default()
    }
    /// Providers.GetFirstOrDefault(ProvNum==n) ?? Providers.GetFirst().
    fn prov_or_first(&self, num: i64) -> Provider {
        self.providers.iter().find(|p| p.prov_num == num).or_else(|| self.providers.first()).cloned().unwrap_or_default()
    }
    fn first_ident(&self, prov: i64, payor: &str) -> Option<String> {
        self.prov_idents.iter().find(|x| x.prov_num == prov && x.payor_id == payor).map(|x| x.id_number.clone())
    }
    fn eclaim_code(&self, filing: i64) -> String {
        self.filing_codes.iter().find(|f| f.ins_filing_code_num == filing).map_or("CI".into(), |f| f.eclaim_code.clone())
    }
    /// Claims.GetAssignmentOfBenefits.
    fn assign_ben(&self) -> bool {
        if self.assign_ben_clinic_pref {
            return false;
        }
        self.sub.assign_ben
    }
    fn pat_id(&self) -> String {
        self.pat_plans.iter().find(|p| p.ins_sub_num == self.sub.ins_sub_num).map(|p| p.pat_id.clone()).unwrap_or_default()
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
    /// Tooth.Display in the office's numbering.
    fn tooth(&self, t: &str) -> String {
        let nom: i64 = self.pref("UseInternationalToothNumbers").parse().unwrap_or(0);
        crate::tooth_chart::display_graphic(t, nom)
    }
    /// Tooth.DisplayRange.
    fn tooth_range(&self, r: &str) -> String {
        let nom: i64 = self.pref("UseInternationalToothNumbers").parse().unwrap_or(0);
        if nom == 0 {
            return crate::treat_plan::display_range(r);
        }
        let t = r.replace(' ', "");
        if t.is_empty() {
            return String::new();
        }
        t.split(',').map(|x| self.tooth(x)).collect::<Vec<_>>().join(",")
    }

    // --- the pay-to and billing address and phone choices --------------------------------------------------------

    fn pay_to_address_part(&self, part: usize) -> String {
        let pick = |c: &Clinic, which: &str| -> String {
            let v = match which {
                "payto" => [&c.pay_to_address, &c.pay_to_address2, &c.pay_to_city, &c.pay_to_state, &c.pay_to_zip],
                "bill" => [&c.billing_address, &c.billing_address2, &c.billing_city, &c.billing_state, &c.billing_zip],
                _ => [&c.address, &c.address2, &c.city, &c.state, &c.zip],
            };
            v[part].clone()
        };
        let pay_to = ["PracticePayToAddress", "PracticePayToAddress2", "PracticePayToCity", "PracticePayToST", "PracticePayToZip"];
        let billing = ["PracticeBillingAddress", "PracticeBillingAddress2", "PracticeBillingCity", "PracticeBillingST", "PracticeBillingZip"];
        let practice = ["PracticeAddress", "PracticeAddress2", "PracticeCity", "PracticeST", "PracticeZip"];
        if let Some(c) = self.clinic.as_ref().filter(|c| !c.pay_to_address.is_empty()) {
            return pick(c, "payto");
        }
        if !self.pref("PracticePayToAddress").is_empty() {
            return self.pref(pay_to[part]);
        }
        if let Some(c) = self.clinic.as_ref().filter(|c| c.use_bill_addr_on_claims && !c.billing_address.is_empty()) {
            return pick(c, "bill");
        }
        if self.pref_bool("UseBillingAddressOnClaims") && !self.pref("PracticeBillingAddress").is_empty() {
            return self.pref(billing[part]);
        }
        if let Some(c) = self.clinic.as_ref().filter(|c| !c.address.is_empty()) {
            return pick(c, "addr");
        }
        self.pref(practice[part])
    }

    /// The billing (and pay-to) phone: the pay-to phone, the clinic's when it bills from its own address, the
    /// practice billing phone, the clinic's, the practice's. `raw`: the last choice is the practice phone whatever its
    /// length.
    fn billing_phone(&self, raw: bool) -> Option<String> {
        let ten = |s: &str| s.chars().count() == 10;
        if !self.pref("PracticePayToAddress").is_empty() && ten(&self.pref("PracticePayToPhone")) {
            return Some(self.pref("PracticePayToPhone"));
        }
        if let Some(c) = self.clinic.as_ref().filter(|c| c.use_bill_addr_on_claims && ten(&c.phone)) {
            return Some(c.phone.clone());
        }
        if self.pref_bool("UseBillingAddressOnClaims") && ten(&self.pref("PracticeBillingPhone")) {
            return Some(self.pref("PracticeBillingPhone"));
        }
        if let Some(c) = self.clinic.as_ref().filter(|c| ten(&c.phone)) {
            return Some(c.phone.clone());
        }
        if raw || ten(&self.pref("PracticePhone")) {
            return Some(self.pref("PracticePhone"));
        }
        None
    }

    fn treat_phone(&self) -> String {
        match &self.clinic {
            None => self.pref("PracticePhone"),
            Some(c) => c.phone.clone(),
        }
    }

    fn dentist_name(p: &Provider) -> String {
        if p.is_not_person {
            format!("{} {}", p.l_name, p.suffix)
        } else {
            format!("{} {} {} {}", p.f_name, p.mi, p.l_name, p.suffix)
        }
    }

    fn diag(&self, list: &[String], k: usize, fmt: &str) -> String {
        let v = list.get(k).cloned().unwrap_or_default();
        match fmt {
            "" => v,
            "NoDec" => v.replace('.', ""),
            _ => String::new(),
        }
    }

    fn icd_version(&self) -> u8 {
        self.dx_versions.first().copied().unwrap_or(0)
    }

    /// One field as TryFillDisplayStrings fills it (before the procedure lines and the medical fields).
    fn field(&self, item: &ClaimFormItem, renaissance: bool) -> String {
        let c = &self.claim;
        let p = &self.pat;
        let s = &self.subscriber;
        let o = &self.other_subscriber;
        let fmt = item.format_string.as_str();
        let has2 = self.plan2.plan_num != 0;
        let name = item.field_name.as_str();
        if let Some(n) = name.strip_prefix("Miss").and_then(|n| n.parse::<u32>().ok()) {
            if (1..=32).contains(&n) && name == format!("Miss{n}") {
                return x(self.missing_teeth.contains(&n.to_string()));
            }
        }
        if let Some(k) = name.strip_prefix("Diagnosis") {
            match k {
                "1" | "2" | "3" | "4" => return self.diag(&self.diagnoses, k.parse::<usize>().unwrap() - 1, fmt),
                _ if k.len() == 1 && ("A"..="L").contains(&k) => return self.diag(&self.all_diagnoses, (k.as_bytes()[0] - b'A') as usize, fmt),
                _ => {}
            }
        }
        let phone_part = |phone: Option<String>, part: u8| -> String {
            match phone {
                Some(ph) if ph.chars().count() == 10 => match part {
                    0 => sub(&ph, 0, Some(3)),
                    1 => sub(&ph, 3, Some(3)),
                    _ => sub(&ph, 6, None),
                },
                _ => String::new(),
            }
        };
        match name {
            "FixedText" => item.format_string.clone(),
            "IsPreAuth" => x(c.claim_type == "PreAuth"),
            "IsStandardClaim" => x(c.claim_type != "PreAuth"),
            "ShowPreauthorizationIfPreauth" => if c.claim_type == "PreAuth" { "Preauthorization".into() } else { String::new() },
            "IsMedicaidClaim" => x(!p.medicaid_id.is_empty()),
            "IsGroupHealthPlan" => {
                let e = self.eclaim_code(self.plan.filing_code);
                x(p.medicaid_id.is_empty() && e != "MC" && e != "CH" && e != "VA")
            }
            "PreAuthString" => c.pre_auth_string.clone(),
            "PriorAuthString" => c.prior_authorization_number.clone(),
            "PriInsCarrierName" => self.carrier.carrier_name.clone(),
            "PriInsAddress" => self.carrier.address.clone(),
            "PriInsAddress2" => self.carrier.address2.clone(),
            "PriInsAddressComplete" => format!("{} {}", self.carrier.address, self.carrier.address2),
            "PriInsCity" => self.carrier.city.clone(),
            "PriInsElectID" => self.carrier.elect_id.clone(),
            "PriInsST" => self.carrier.state.clone(),
            "PriInsZip" => self.carrier.zip.clone(),
            "OtherInsExists" => x(has2),
            "OtherInsNotExists" => x(!has2),
            "OtherInsExistsDent" => x(has2 && !self.plan2.is_medical),
            "OtherInsExistsMed" => x(has2 && self.plan2.is_medical),
            "OtherInsSubscrLastFirst" if has2 => format!("{}, {} {}", o.l_name, o.f_name, o.middle_i),
            "OtherInsSubscrDOB" if has2 => fdate(o.birthdate, fmt),
            "OtherInsSubscrIsMale" => x(has2 && o.gender == PatientGender::Male),
            "OtherInsSubscrIsFemale" => x(has2 && o.gender == PatientGender::Female),
            "OtherInsSubscrIsGenderUnknown" => x(has2 && gender_x(o.gender, "U")),
            "OtherInsSubscrGender" if has2 => gender_letter(o.gender).into(),
            "OtherInsSubscrID" if has2 => self.sub2.subscriber_id.clone(),
            "OtherInsGroupNum" if has2 => self.plan2.group_num.clone(),
            "OtherInsRelatIsSelf" => x(has2 && c.pat_relat2 == Relat::Self_),
            "OtherInsRelatIsSpouse" => x(has2 && c.pat_relat2 == Relat::Spouse),
            "OtherInsRelatIsChild" => x(has2 && c.pat_relat2 == Relat::Child),
            "OtherInsRelatIsOther" => x(has2 && relat_other(c.pat_relat2)),
            "OtherInsCarrierName" if has2 => self.carrier2.carrier_name.clone(),
            "OtherInsAddress" if has2 => self.carrier2.address.clone(),
            "OtherInsCity" if has2 => self.carrier2.city.clone(),
            "OtherInsElectID" if has2 => self.carrier2.elect_id.clone(),
            "OtherInsST" if has2 => self.carrier2.state.clone(),
            "OtherInsZip" if has2 => self.carrier2.zip.clone(),
            "SubscrLastFirst" => format!("{}, {} {}", s.l_name, s.f_name, s.middle_i),
            "SubscrLastName" => s.l_name.clone(),
            "SubscrFirstName" => s.f_name.clone(),
            "SubscrAddress" => s.address.clone(),
            "SubscrAddress2" => s.address2.clone(),
            "SubscrAddressComplete" => format!("{} {}", s.address, s.address2),
            "SubscrCity" => s.city.clone(),
            "SubscrST" => s.state.clone(),
            "SubscrZip" => s.zip.clone(),
            "SubscrPhone" => {
                if renaissance {
                    sub(&s.hm_phone, 0, Some(14))
                } else {
                    phone_1500(&s.hm_phone)
                }
            }
            "SubscrDOB" => fdate(s.birthdate, fmt),
            "SubscrIsMale" => x(s.gender == PatientGender::Male),
            "SubscrIsFemale" => x(s.gender == PatientGender::Female),
            "SubscrIsGenderUnknown" => x(gender_x(s.gender, "U")),
            "SubscrGender" => gender_letter(s.gender).into(),
            "SubscrIsMarried" => x(s.position == PatientPosition::Married),
            "SubscrIsSingle" => x(single(s.position)),
            "SubscrID" => {
                let id = self.pat_id();
                if id.is_empty() { self.sub.subscriber_id.clone() } else { id }
            }
            "SubscrIDStrict" => self.sub.subscriber_id.clone(),
            "SubscrIsFTStudent" => x(s.student_status == "F"),
            "SubscrIsPTStudent" => x(s.student_status == "P"),
            "GroupName" => self.plan.group_name.clone(),
            "GroupNum" => self.plan.group_num.clone(),
            "DivisionNo" => self.plan.division_no.clone(),
            "EmployerName" => self.employer_name.clone(),
            "RelatIsSelf" => x(c.pat_relat == Relat::Self_),
            "RelatIsSpouse" => x(c.pat_relat == Relat::Spouse),
            "RelatIsChild" => x(c.pat_relat == Relat::Child),
            "RelatIsOther" => x(relat_other(c.pat_relat)),
            "Relationship" => c.pat_relat.name().into(),
            "IsFTStudent" => x(p.student_status == "F"),
            "IsPTStudent" => x(p.student_status == "P"),
            "IsStudent" => x(p.student_status == "P" || p.student_status == "F"),
            "CollegeName" => p.school_name.clone(),
            "PatientLastFirst" => format!("{}, {} {}", p.l_name, p.f_name, p.middle_i),
            "PatientLastFirstMiCommas" => {
                let mi = p.middle_i.chars().next().map(|c| format!(", {c}")).unwrap_or_default();
                format!("{}, {}{}", p.l_name, p.f_name, mi)
            }
            "PatientFirstMiddleLast" => format!("{} {} {}", p.f_name, p.middle_i, p.l_name),
            "PatientFirstName" => p.f_name.clone(),
            "PatientMiddleName" => p.middle_i.clone(),
            "PatientLastName" => p.l_name.clone(),
            "PatientAddress" => p.address.clone(),
            "PatientAddress2" => p.address2.clone(),
            "PatientAddressComplete" => format!("{} {}", p.address, p.address2),
            "PatientCity" => p.city.clone(),
            "PatientST" => p.state.clone(),
            "PatientZip" => p.zip.clone(),
            "PatientPhone" => {
                if renaissance {
                    sub(&p.hm_phone, 0, Some(14))
                } else {
                    phone_1500(&p.hm_phone)
                }
            }
            "PatientDOB" => fdate(p.birthdate, fmt),
            "PatientIsMale" => x(p.gender == PatientGender::Male),
            "PatientIsFemale" => x(p.gender == PatientGender::Female),
            "PatientIsGenderUnknown" => x(gender_x(p.gender, "U")),
            "PatientGender" => {
                if p.gender == PatientGender::Male {
                    "Male".into()
                } else if p.gender == PatientGender::Female {
                    "Female".into()
                } else {
                    "Unknown".into()
                }
            }
            "PatientGenderLetter" => gender_letter(p.gender).into(),
            "PatientIsMarried" => x(p.position == PatientPosition::Married),
            "PatientIsSingle" => x(single(p.position)),
            "PatIDFromPatPlan" => self.pat_id(),
            "PatientSSN" => {
                if p.ssn.chars().count() == 9 {
                    format!("{}-{}-{}", sub(&p.ssn, 0, Some(3)), sub(&p.ssn, 3, Some(2)), sub(&p.ssn, 5, None))
                } else {
                    p.ssn.clone()
                }
            }
            "PatientMedicaidID" => p.medicaid_id.clone(),
            "PatientID-MedicaidOrSSN" => if p.medicaid_id.is_empty() { p.ssn.clone() } else { p.medicaid_id.clone() },
            "PatientChartNum" => p.chart_number.clone(),
            "PatientPatNum" => p.pat_num.to_string(),
            "Remarks" => {
                let mut r = String::new();
                if !c.attachment_id.is_empty() && !c.claim_note.starts_with(&c.attachment_id) {
                    r = format!("{} ", c.attachment_id);
                }
                r + &c.claim_note
            }
            "PatientRelease" => if self.sub.release_info { "Signature on File".into() } else { String::new() },
            "PatientReleaseDate" if self.sub.release_info => fdate(self.date_signature, fmt),
            "PatientAssignment" => if self.assign_ben() { "Signature on File".into() } else { String::new() },
            "PatientAssignmentDate" if self.assign_ben() => fdate(self.date_signature, fmt),
            "PlaceIsOffice" => x(c.place_service == PlaceOfService::Office),
            "PlaceIsHospADA2002" => x(c.place_service == PlaceOfService::InpatHospital || c.place_service == PlaceOfService::OutpatHospital),
            "PlaceIsExtCareFacilityADA2002" => x(c.place_service == PlaceOfService::CustodialCareFacility || c.place_service == PlaceOfService::SkilledNursFac),
            "PlaceIsOtherADA2002" => x(c.place_service == PlaceOfService::PatientsHome || c.place_service == PlaceOfService::OtherLocation),
            "PlaceIsInpatHosp" => x(c.place_service == PlaceOfService::InpatHospital),
            "PlaceIsOutpatHosp" => x(c.place_service == PlaceOfService::OutpatHospital),
            "PlaceIsAdultLivCareFac" => x(c.place_service == PlaceOfService::CustodialCareFacility),
            "PlaceIsSkilledNursFac" => x(c.place_service == PlaceOfService::SkilledNursFac),
            "PlaceIsPatientsHome" => x(c.place_service == PlaceOfService::PatientsHome),
            "PlaceIsOtherLocation" => x(c.place_service == PlaceOfService::OtherLocation),
            "PlaceNumericCode" => crate::x837::place_service_code(c.place_service).into(),
            "IsRadiographsAttached" => x(c.radiographs > 0),
            "RadiographsNumAttached" => c.radiographs.to_string(),
            "RadiographsNotAttached" => x(c.radiographs == 0),
            "IsEnclosuresAttached" => {
                let f = &c.attached_flags;
                let yes = c.radiographs > 0 || c.attached_images > 0 || c.attached_models > 0 || ["EoB", "Note", "Perio", "Misc"].iter().any(|t| f.contains(t));
                if yes { "Y".into() } else { "N".into() }
            }
            "AttachedImagesNum" => c.attached_images.to_string(),
            "AttachedModelsNum" => c.attached_models.to_string(),
            "IsNotOrtho" => x(!c.is_ortho),
            "IsOrtho" => x(c.is_ortho),
            "DateOrthoPlaced" if chrono::Datelike::year(&c.ortho_date) > 1880 => fdate(c.ortho_date, fmt),
            "MonthsOrthoRemaining" if c.ortho_remain_m > 0 => c.ortho_remain_m.to_string(),
            "MonthsOrthoTotal" if c.ortho_total_m > 0 => c.ortho_total_m.to_string(),
            "IsNotProsth" => x(c.is_prosthesis == "N"),
            "IsInitialProsth" => x(c.is_prosthesis == "I"),
            "IsNotReplacementProsth" => x(c.is_prosthesis != "R"),
            "IsReplacementProsth" => x(c.is_prosthesis == "R"),
            "DatePriorProsthPlaced" if chrono::Datelike::year(&c.prior_date) > 1860 => fdate(c.prior_date, fmt),
            "IsOccupational" => x(c.accident_related == "E"),
            "IsNotOccupational" => x(c.accident_related != "E"),
            "IsAutoAccident" => x(c.accident_related == "A"),
            "IsNotAutoAccident" => x(c.accident_related != "A"),
            "IsOtherAccident" => x(c.accident_related == "O"),
            "IsNotOtherAccident" => x(c.accident_related != "O"),
            "IsNotAccident" => x(c.accident_related.is_empty()),
            "IsAccident" => x(!c.accident_related.is_empty()),
            "AccidentDate" if chrono::Datelike::year(&c.accident_date) > 1860 => fdate(c.accident_date, fmt),
            "AccidentST" => c.accident_st.clone(),
            "BillingDentist" => Self::dentist_name(&self.prov_bill),
            "BillingDentistMedicaidID" => self.prov_bill.medicaid_id.clone(),
            "BillingDentistProviderID" => self.first_ident(c.prov_bill, &self.carrier.elect_id).unwrap_or_default(),
            "BillingDentistNPI" => self.prov_bill.national_prov_id.clone(),
            "BillingDentistLicenseNum" => self.prov_clinic_bill.as_ref().map(|x| x.state_license.clone()).unwrap_or_default(),
            "BillingDentistSSNorTIN" => self.prov_bill.ssn.clone(),
            "BillingDentistNumIsSSN" => x(!self.prov_bill.using_tin),
            "BillingDentistNumIsTIN" => x(self.prov_bill.using_tin),
            "BillingDentistPh123" | "PayToDentistPh123" => phone_part(self.billing_phone(false), 0),
            "BillingDentistPh456" | "PayToDentistPh456" => phone_part(self.billing_phone(false), 1),
            "BillingDentistPh78910" | "PayToDentistPh78910" => phone_part(self.billing_phone(false), 2),
            "BillingDentistPhoneFormatted" | "PayToDentistPhoneFormatted" => {
                self.billing_phone(false).filter(|ph| ph.chars().count() == 10).map(|ph| crate::setup_provs::phone_reformat(&ph)).unwrap_or_default()
            }
            "BillingDentistPhoneRaw" | "PayToDentistPhoneRaw" => self.billing_phone(true).unwrap_or_default(),
            "PayToDentistAddress" => self.pay_to_address_part(0),
            "PayToDentistAddress2" => self.pay_to_address_part(1),
            "PayToDentistCity" => self.pay_to_address_part(2),
            "PayToDentistST" => self.pay_to_address_part(3),
            "PayToDentistZip" => self.pay_to_address_part(4),
            "TreatingDentist" => Self::dentist_name(&self.prov_treat),
            "TreatingDentistFName" => self.prov_treat.f_name.clone(),
            "TreatingDentistLName" => self.prov_treat.l_name.clone(),
            "TreatingDentistSignature" if self.prov_treat.sig_on_file => {
                if self.pref_bool("ClaimFormTreatDentSaysSigOnFile") {
                    "Signature on File".into()
                } else {
                    let t = &self.prov_treat;
                    format!("{} {} {} {}", t.f_name, t.mi, t.l_name, t.suffix)
                }
            }
            "TreatingDentistSigDate" if self.prov_treat.sig_on_file => fdate(self.date_signature, fmt),
            "TreatingDentistMedicaidID" => self.prov_treat.medicaid_id.clone(),
            "TreatingDentistProviderID" => self.first_ident(c.prov_treat, &self.carrier.elect_id).unwrap_or_default(),
            "TreatingDentistNPI" => self.prov_treat.national_prov_id.clone(),
            "TreatingDentistLicense" => self.prov_clinic_treat.as_ref().map(|x| x.state_license.clone()).unwrap_or_default(),
            "TreatingDentistAddress" => self.clinic.as_ref().map_or(self.pref("PracticeAddress"), |c| c.address.clone()),
            "TreatingDentistAddress2" => self.clinic.as_ref().map_or(self.pref("PracticeAddress2"), |c| c.address2.clone()),
            "TreatingDentistCity" => self.clinic.as_ref().map_or(self.pref("PracticeCity"), |c| c.city.clone()),
            "TreatingDentistST" => self.clinic.as_ref().map_or(self.pref("PracticeST"), |c| c.state.clone()),
            "TreatingDentistZip" => self.clinic.as_ref().map_or(self.pref("PracticeZip"), |c| c.zip.clone()),
            "TreatingDentistPh123" => phone_part(Some(self.treat_phone()), 0),
            "TreatingDentistPh456" => phone_part(Some(self.treat_phone()), 1),
            "TreatingDentistPh78910" => phone_part(Some(self.treat_phone()), 2),
            "TreatingDentistPhoneRaw" => self.treat_phone(),
            "TreatingProviderSpecialty" => self.taxonomy(&self.prov_treat),
            "TotalPages" => String::new(),
            "ReferringProvNPI" => self.referral.as_ref().map(|r| r.national_prov_id.clone()).unwrap_or_default(),
            "ReferringProvNameFL" => self.referral.as_ref().map(crate::x837::referral_name_fl).unwrap_or_default(),
            "MedUniformBillType" => c.uniform_bill_type.clone(),
            "MedAdmissionTypeCode" => c.admission_type_code.clone(),
            "MedAdmissionSourceCode" => c.admission_source_code.clone(),
            "MedPatientStatusCode" => c.patient_status_code.clone(),
            "MedAccidentCode" => match c.accident_related.as_str() {
                "A" => "01".into(),
                "E" => "04".into(),
                _ => String::new(),
            },
            "ICDindicator" => match self.icd_version() {
                9 => "9".into(),
                10 => "0".into(),
                _ => String::new(),
            },
            "ICDindicatorAB" => match self.icd_version() {
                9 => "B".into(),
                10 => "AB".into(),
                _ => String::new(),
            },
            "AcceptAssignmentY" => x(self.assign_ben()),
            "AcceptAssignmentN" => x(!self.assign_ben()),
            "ClaimIdentifier" => c.claim_identifier.clone(),
            "OrigRefNum" => c.orig_ref_num.clone(),
            "CorrectionType" => {
                if c.correction_type == ClaimCorrectionType::Replacement {
                    "7".into()
                } else if c.correction_type == ClaimCorrectionType::Void {
                    "8".into()
                } else {
                    String::new()
                }
            }
            "DateIllnessInjuryPreg" if chrono::Datelike::year(&c.date_illness_injury_preg) > 1880 => fdate(c.date_illness_injury_preg, fmt),
            "DateIllnessInjuryPregQualifier" => {
                if c.date_illness_injury_preg_qualifier.0 == 0 {
                    String::new()
                } else {
                    format!("{:03}", c.date_illness_injury_preg_qualifier.0)
                }
            }
            "DateLastSRP" => self.most_recent_srp().map(|d| netfmt::short(d)).unwrap_or_default(),
            "DateOther" if chrono::Datelike::year(&c.date_other) > 1880 => fdate(c.date_other, fmt),
            "DateOtherQualifier" => if c.date_other_qualifier == 0 { String::new() } else { format!("{:03}", c.date_other_qualifier) },
            "IsOutsideLab" => x(c.is_outside_lab),
            "IsNotOutsideLab" => x(!c.is_outside_lab),
            "OfficeNumber" => self.prov_treat.canadian_office_num.clone(),
            "OutsideLabFee" if c.is_outside_lab => famount(c.claim_fee, fmt),
            _ => String::new(),
        }
    }

    /// Procedures.GetMostRecentSRP's date: the latest complete or existing-other procedure in the SRP code group.
    fn most_recent_srp(&self) -> Option<chrono::NaiveDate> {
        let mut list: Vec<&Procedure> = self.procs.iter().filter(|p| (p.proc_status == ProcStat::EO || p.proc_status == ProcStat::C) && self.srp_codes.contains(&p.code_num)).collect();
        list.sort_by_key(|p| p.proc_date);
        list.last().map(|p| p.proc_date)
    }

    /// GetProcInfo: a procedure line's value (`index` from 1).
    fn proc_info(&self, field: &str, index: usize, fmt: &str) -> String {
        let Some(cp) = index.checked_sub(1).and_then(|i| self.claim_procs.get(i)) else { return String::new() };
        let proc = self.proc(cp.proc_num);
        let code = self.code(proc.code_num);
        let drug = || -> (String, f32) {
            let mut qty = proc.drug_qty;
            let unit = match proc.drug_unit {
                EnumProcDrugUnit::Gram => "GR",
                EnumProcDrugUnit::InternationalUnit => "F2",
                EnumProcDrugUnit::Milligram => {
                    qty /= 1000.0;
                    "GR"
                }
                EnumProcDrugUnit::Milliliter => "ML",
                _ => "UN",
            };
            (unit.into(), qty)
        };
        match field {
            "System" => return "JP".into(),
            "Code" => return cp.code_sent.clone(),
            "Fee" => return famount(cp.fee_billed, fmt),
            "RevCode" => return proc.rev_code.clone(),
            "CodeMod1" => return proc.code_mod1.clone(),
            "CodeMod2" => return proc.code_mod2.clone(),
            "CodeMod3" => return proc.code_mod3.clone(),
            "CodeMod4" => return proc.code_mod4.clone(),
            "Minutes" => {
                if proc.proc_time.is_zero() || proc.proc_time_end.is_zero() {
                    return String::new();
                }
                return (proc.proc_time_end - proc.proc_time).num_minutes().to_string();
            }
            "UnitQty" => return proc.unit_qty.to_string(),
            "BaseUnits" => return proc.base_units.to_string(),
            "Desc" => {
                if !code.drug_ndc.is_empty() {
                    let (unit, qty) = drug();
                    return format!("N4{}{}{:.3}", code.drug_ndc, unit, qty);
                }
                let sent = self.code_by_str(&cp.code_sent);
                let mut descript = sent.descript.clone();
                if self.pref_bool("ClaimPrintProcChartedDesc")
                    && (code.alternate_code1.is_empty() || !self.plan.use_alt_code)
                    && (code.medical_code.is_empty() || !self.plan.is_medical)
                {
                    descript = code.descript.clone();
                }
                if sent.treat_area == TreatmentArea::Quad {
                    return format!("{} {}", proc.surf, descript);
                }
                return descript;
            }
            "Date" => {
                if self.claim.claim_type == "PreAuth" {
                    return String::new();
                }
                return fdate(cp.proc_date, fmt);
            }
            "TreatDentMedicaidID" | "TreatProvNPI" | "TreatProvSpecialty" => {
                if cp.prov_num == 0 {
                    return String::new();
                }
                let pr = self.prov_or_first(cp.prov_num);
                return match field {
                    "TreatDentMedicaidID" => pr.medicaid_id,
                    "TreatProvNPI" => pr.national_prov_id,
                    _ => self.taxonomy(&pr),
                };
            }
            "PlaceNumericCode" => return crate::x837::place_service_code(self.claim.place_service).into(),
            "Diagnosis" => {
                if proc.diagnostic_code.is_empty() {
                    return String::new();
                }
                if let Some(d) = self.diagnoses.iter().position(|x| *x == proc.diagnostic_code) {
                    return (d + 1).to_string();
                }
                return proc.diagnostic_code.clone();
            }
            "DiagnosisPoint" => {
                if proc.diagnostic_code.is_empty() {
                    return String::new();
                }
                let mut out = String::new();
                for (d, code) in self.all_diagnoses.iter().enumerate() {
                    if code.is_empty() {
                        continue;
                    }
                    if *code == proc.diagnostic_code || *code == proc.diagnostic_code2 || *code == proc.diagnostic_code3 || *code == proc.diagnostic_code4 {
                        out.push((b'A' + d as u8) as char);
                    }
                }
                return out;
            }
            "Lab" | "FeeMinusLab" => return String::new(),
            "IsEmergency" => return if proc.urgency == ProcUrgency::Emergency { "Y".into() } else { String::new() },
            "eClaimNote" => return proc.claim_note.clone(),
            "DrugNDC" => {
                if !code.drug_ndc.is_empty() {
                    let (unit, qty) = drug();
                    return format!("N4{} {}{:.3}", code.drug_ndc, unit, qty);
                }
                return String::new();
            }
            _ => {}
        }
        let (mut area, mut tooth, mut surf) = (String::new(), String::new(), String::new());
        let ta = code.treat_area;
        if ta == TreatmentArea::Surf {
            tooth = self.tooth(&proc.tooth_num);
            surf = crate::x837::surf_tidy_for_claims(&proc.surf, &proc.tooth_num);
        }
        if ta == TreatmentArea::Tooth {
            tooth = self.tooth(&proc.tooth_num);
        }
        if ta == TreatmentArea::Quad {
            area = area_to_code(&proc.surf).into();
        }
        if ta == TreatmentArea::Sextant {
            area = String::new();
        }
        if ta == TreatmentArea::Arch {
            area = area_to_code(&proc.surf).into();
        }
        if ta == TreatmentArea::ToothRange || code.area_also_tooth_range {
            tooth = self.tooth_range(&proc.tooth_range);
        }
        if ta == TreatmentArea::Mouth {
            area = "00".into();
        }
        match field {
            "Area" => area,
            "ToothNum" => tooth,
            "Surface" => surf,
            "ToothNumOrArea" => if tooth.is_empty() { area } else { tooth },
            _ => String::new(),
        }
    }

    fn unit_qty(&self, index: usize) -> String {
        let qty = if self.plan.show_base_units {
            try_i16(&self.proc_info("BaseUnits", index, "")) + try_i16(&self.proc_info("UnitQty", index, ""))
        } else {
            let u = self.proc_info("UnitQty", index, "");
            if u.is_empty() { 0 } else { try_i16(&u) }
        };
        if qty == 0 { String::new() } else { qty.to_string() }
    }

    fn system_and_teeth(&self, index: usize) -> String {
        let t = self.proc_info("ToothNum", index, "");
        if t.is_empty() {
            let area = self.proc_info("Area", index, "");
            if area.is_empty() {
                return String::new();
            }
            return format!("JO{area}");
        }
        format!("JP{}", remove_tooth_range_format(&t).join(" "))
    }

    fn supplemental(&self, index: usize) -> String {
        let mut list = vec![];
        let st = self.system_and_teeth(index);
        if st.is_empty() {
            let ndc = self.proc_info("DrugNDC", index, "");
            if !ndc.is_empty() {
                list.push(ndc);
            }
        } else {
            list.push(st);
        }
        let note = self.proc_info("eClaimNote", index, "");
        if !note.is_empty() {
            list.push(format!("ZZ {note}"));
        }
        list.join("   ").chars().take(61).collect()
    }

    /// FillProcStrings for one field: P1..P15 lines, the page's total fee and the date of service. None when the
    /// field isn't one of them.
    fn proc_field(&self, item: &ClaimFormItem, start: usize, per_page: usize) -> Option<String> {
        let name = item.field_name.as_str();
        let fmt = item.format_string.as_str();
        if name == "TotalFee" {
            let fee: f64 = (start..start + per_page).filter_map(|f| self.claim_procs.get(f)).map(|cp| cp.fee_billed).sum();
            return Some(famount(fee, fmt));
        }
        if name == "DateService" {
            return Some(fdate(self.claim.date_service, fmt));
        }
        let rest = name.strip_prefix('P')?;
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let n: usize = digits.parse().ok()?;
        if !(1..=15).contains(&n) || digits.starts_with('0') {
            return None;
        }
        let i = n + start;
        let v = match &rest[digits.len()..] {
            "SystemAndTeeth" => self.system_and_teeth(i),
            "SupplementalInfo" => self.supplemental(i),
            "Date" => self.proc_info("Date", i, fmt),
            "Area" => self.proc_info("Area", i, ""),
            "System" => self.proc_info("System", i, ""),
            "ToothNumber" => self.proc_info("ToothNum", i, ""),
            "Surface" => self.proc_info("Surface", i, ""),
            "Code" => self.proc_info("Code", i, ""),
            "Description" => self.proc_info("Desc", i, ""),
            "Fee" => self.proc_info("Fee", i, fmt),
            "TreatDentMedicaidID" => self.proc_info("TreatDentMedicaidID", i, ""),
            "PlaceNumericCode" => self.proc_info("PlaceNumericCode", i, ""),
            "Diagnosis" => self.proc_info("Diagnosis", i, ""),
            "DiagnosisPoint" => self.proc_info("DiagnosisPoint", i, ""),
            "Lab" => self.proc_info("Lab", i, ""),
            "FeeMinusLab" => self.proc_info("FeeMinusLab", i, ""),
            "ToothNumOrArea" => self.proc_info("ToothNumOrArea", i, ""),
            "TreatProvNPI" => self.proc_info("TreatProvNPI", i, ""),
            "TreatProvSpecialty" => self.proc_info("TreatProvSpecialty", i, ""),
            "RevCode" => self.proc_info("RevCode", i, ""),
            "CodeMod1" => self.proc_info("CodeMod1", i, ""),
            "CodeMod2" => self.proc_info("CodeMod2", i, ""),
            "CodeMod3" => self.proc_info("CodeMod3", i, ""),
            "CodeMod4" => self.proc_info("CodeMod4", i, ""),
            "Minutes" => self.proc_info("Minutes", i, ""),
            "UnitQty" => self.unit_qty(i),
            "UnitQtyOrCount" => {
                let teeth = remove_tooth_range_format(&self.proc_info("ToothNum", i, ""));
                if teeth.len() <= 1 { self.unit_qty(i) } else { teeth.len().to_string() }
            }
            "CodeAndMods" => ["Code", "CodeMod1", "CodeMod2", "CodeMod3", "CodeMod4"].iter().map(|f| self.proc_info(f, i, "")).collect(),
            "IsEmergency" => self.proc_info("IsEmergency", i, ""),
            "eClaimNote" => self.proc_info("eClaimNote", i, ""),
            _ => return None,
        };
        Some(v)
    }

    /// ProcLimitForFormat: the last procedure line the form has a fee for (else a code), else 10.
    pub fn lines_per_page(&self) -> usize {
        lines_per_page(&self.form.items)
    }

    /// The number of pages: one per form-full of procedure lines, at least one.
    pub fn page_count(&self) -> usize {
        if self.blank || self.claim_procs.is_empty() {
            return 1;
        }
        self.claim_procs.len().div_ceil(self.lines_per_page())
    }

    /// The text of every item on page `page` (from 0), in the form's item order.
    pub fn page_strings(&self, page: usize) -> Vec<String> {
        if self.blank {
            return vec![String::new(); self.form.items.len()];
        }
        let per = self.lines_per_page();
        let mut out: Vec<String> = self.form.items.iter().map(|i| self.field(i, false)).collect();
        for (k, item) in self.form.items.iter().enumerate() {
            if let Some(v) = self.proc_field(item, page * per, per) {
                out[k] = v;
            }
        }
        if self.plans.iter().any(|p| p.is_medical) {
            self.med_ins_strings(&mut out);
            self.med_value_codes(&mut out);
            self.med_cond_codes(&mut out);
        }
        out
    }

    /// FillMedValueCodes: the UB04's value codes, in 24.3's slot order.
    fn med_value_codes(&self, out: &mut [String]) {
        if self.val_codes.is_empty() {
            return;
        }
        let mut slots: Vec<ClaimValCodeLog> = self.val_codes.iter().take(12).cloned().collect();
        while slots.len() < 12 {
            slots.push(ClaimValCodeLog::default());
        }
        let map: [(&str, usize); 12] =
            [("39a", 0), ("40a", 1), ("41a", 2), ("39b", 3), ("40b", 4), ("41b", 5), ("39c", 6), ("40c", 7), ("41c", 8), ("39d", 9), ("40d", 10), ("41d", 11)];
        for (k, item) in self.form.items.iter().enumerate() {
            for (suffix, slot) in map {
                if item.field_name == format!("MedValCode{suffix}") {
                    out[k] = slots[slot].val_code.clone();
                } else if item.field_name == format!("MedValAmount{suffix}") {
                    let a = slots[slot].val_amount;
                    out[k] = if a == 0.0 {
                        String::new()
                    } else if item.format_string == "NoDec" {
                        netfmt::decimal(a, "F").replace('.', " ")
                    } else if item.format_string.is_empty() {
                        crate::x837::net_g(a)
                    } else {
                        netfmt::decimal(a, &item.format_string)
                    };
                }
            }
        }
    }

    /// FillMedCondCodes: the UB04's condition codes 18 to 28.
    fn med_cond_codes(&self, out: &mut [String]) {
        let Some(c) = &self.cond_codes else { return };
        let codes = [&c.code0, &c.code1, &c.code2, &c.code3, &c.code4, &c.code5, &c.code6, &c.code7, &c.code8, &c.code9, &c.code10];
        for (k, item) in self.form.items.iter().enumerate() {
            if let Some(n) = item.field_name.strip_prefix("MedConditionCode").and_then(|n| n.parse::<usize>().ok()) {
                if (18..=28).contains(&n) {
                    out[k] = codes[n - 18].clone();
                }
            }
        }
    }

    /// FillMedInsStrings: the UB04's payer lines (A, B or C by the plan's order, C for Medicaid).
    fn med_ins_strings(&self, out: &mut [String]) {
        let pp = self.pat_plans.iter().find(|p| p.ins_sub_num == self.claim.ins_sub_num);
        let filing = self.eclaim_code(self.plan.filing_code);
        let line = if filing == "MC" {
            "C"
        } else {
            match pp.map(|p| p.ordinal) {
                Some(2) => "B",
                Some(3) => "C",
                _ => "A",
            }
        };
        let (mut prior_a, mut prior_b) = (0.0f64, 0.0f64);
        for cpc in &self.claim_procs_for_claim {
            for cp in &self.claim_procs_for_pat {
                let valid = cp.proc_num == cpc.proc_num
                    && cp.ins_sub_num != cpc.ins_sub_num
                    && (cp.status == ClaimProcStatus::CapClaim || cp.status == ClaimProcStatus::Received || cp.status == ClaimProcStatus::Supplemental);
                if !valid {
                    continue;
                }
                if filing == "MC" {
                    let code = self.plans.iter().find(|p| p.plan_num == cp.plan_num).map(|p| self.eclaim_code(p.filing_code)).unwrap_or_default();
                    if code == "16" || code == "MB" {
                        prior_a += cp.ins_pay_amt;
                    } else {
                        prior_b += cp.ins_pay_amt;
                    }
                } else if let Some(p) = self.pat_plans.iter().find(|p| p.ins_sub_num == cp.ins_sub_num) {
                    if p.ordinal == 1 {
                        prior_a += cp.ins_pay_amt;
                    } else if p.ordinal == 2 {
                        prior_b += cp.ins_pay_amt;
                    }
                }
            }
        }
        let f = |suffix: &str| format!("MedIns{line}{suffix}");
        for (k, item) in self.form.items.iter().enumerate() {
            let name = item.field_name.as_str();
            let fmt = item.format_string.as_str();
            if name == "MedInsCrossoverIndicator" {
                if filing == "MB" {
                    out[k] = "XOVR".into();
                }
            } else if name == f("Name") {
                out[k] = self.carrier.carrier_name.clone();
            } else if name == f("PlanID") {
            } else if name == f("RelInfo") {
                out[k] = x(self.sub.release_info);
            } else if name == f("AssignBen") {
                out[k] = x(self.assign_ben());
            } else if name == "MedInsAPriorPmt" {
                if prior_a != 0.0 {
                    out[k] = famount(prior_a, fmt);
                }
            } else if name == "MedInsBPriorPmt" {
                if prior_b != 0.0 {
                    out[k] = famount(prior_b, fmt);
                }
            } else if name == f("AmtDue") {
                out[k] = famount(self.claim.claim_fee - prior_a - prior_b - self.val_amount_23, fmt);
            } else if name == f("OtherProvID") {
                let pr = self.prov_or_first(self.claim.prov_bill);
                let id = if pr.prov_num > 0 && !self.carrier.elect_id.is_empty() { self.first_ident(pr.prov_num, &self.carrier.elect_id) } else { None };
                out[k] = id.unwrap_or_default();
            } else if name == f("InsuredName") {
                out[k] = self.insured_name.clone();
            } else if name == f("Relation") {
                out[k] = match self.claim.pat_relat {
                    Relat::Spouse => "01",
                    Relat::Self_ => "18",
                    Relat::Child => "19",
                    Relat::Employee => "20",
                    Relat::LifePartner => "53",
                    _ => "G8",
                }
                .into();
            } else if name == f("InsuredID") {
                out[k] = self.sub.subscriber_id.clone();
            } else if name == f("GroupName") {
                out[k] = self.plan.group_name.clone();
            } else if name == f("GroupNum") {
                out[k] = self.plan.group_num.clone();
            } else if name == f("AuthCode") {
                out[k] = self.claim.pre_auth_string.clone();
            } else if name == f("Employer") {
                out[k] = self.employers.iter().find(|e| e.employer_num == self.plan.employer_num).map(|e| e.emp_name.clone()).unwrap_or_default();
            }
        }
    }
}

/// AreaToCode: quadrants and arches as claim area codes.
fn area_to_code(area: &str) -> &'static str {
    match area {
        "U" => "01",
        "L" => "02",
        "UR" => "10",
        "UL" => "20",
        "LL" => "30",
        "LR" => "40",
        _ => "",
    }
}

/// ProcLimitForFormat.
pub fn lines_per_page(items: &[ClaimFormItem]) -> usize {
    let last = |suffix: &str| (0..=15).filter(|i| items.iter().any(|it| it.field_name == format!("P{i}{suffix}"))).max().unwrap_or(0);
    let mut n = last("Fee");
    if n == 0 {
        n = last("Code");
    }
    if n == 0 { 10 } else { n }
}

// --- drawing ---------------------------------------------------------------------------------------------------

/// 1/100 inch in points.
fn pt(v: f32) -> f32 {
    (v as f64 * 0.72) as f32
}

/// The font the measuring and drawing use for the form's font name (GDI's substitute when it isn't installed).
fn form_font(name: &str) -> String {
    if crate::sheets_fill::measure::face_data(name, false).is_some() && !name.trim().is_empty() {
        name.to_string()
    } else {
        "Microsoft Sans Serif".to_string()
    }
}

/// Graphics.MeasureString(text, font).Width in 1/100 inch (the printer's page unit): the characters' advances to
/// the last one that isn't a space, and GDI+'s padding of a sixth of an em on each side.
pub fn measure_width(text: &str, font: &str, size: f32) -> f32 {
    let font = form_font(font);
    let line = text.split(['\r', '\n']).map(|l| {
        let adv = crate::sheets_fill::measure::gdi_advances(l, &font, size, false);
        adv.iter().take(l.trim_end().chars().count()).sum::<f32>() * 100.0 / 72.0
    });
    let w = line.fold(0.0f32, f32::max);
    if text.is_empty() {
        return 0.0;
    }
    w + 2.0 * size * 100.0 / 72.0 / 6.0
}

/// One page of a claim form as pd2_PrintPage draws it: the background picture when the form prints its pictures, each
/// field's text in the item's box (offset by the form's offsets), fees and the other amounts ending at the item's
/// position.
pub fn draw_page(form: &Form, strings: &[String], background: &dyn Fn(&ClaimFormItem) -> Option<std::sync::Arc<image::RgbaImage>>) -> Page {
    let mut ops = vec![];
    let font = form_font(&form.form.font_name);
    let size = form.form.font_size;
    let (ox, oy) = (form.form.offset_x as f32, form.form.offset_y as f32);
    for (k, item) in form.items.iter().enumerate() {
        if !item.image_file_name.is_empty() {
            if !form.form.print_images {
                continue;
            }
            if let Some(img) = background(item) {
                ops.push(Op::Image { x: pt(item.x_pos + ox), y: pt(item.y_pos + oy), w: pt(item.width), h: pt(item.height), image: img });
            }
            continue;
        }
        let text = strings.get(k).map(String::as_str).unwrap_or("");
        let mut left = item.x_pos + ox;
        if right_aligned(&item.field_name) {
            left -= measure_width(text, &font, size);
        }
        draw_box(&mut ops, text, &font, size, (left, item.y_pos + oy, item.width, item.height));
    }
    Page { width: pt(form.form.width.max(1) as f32), height: pt(form.form.height.max(1) as f32), ops }
}

/// Graphics.DrawString in a RectangleF on the printer (1/100 inch): wrapped at the box's width, the lines that fit in
/// its height, a sixth of an em in from its left, the last line that fits cut by character.
fn draw_box(ops: &mut Vec<Op>, text: &str, font: &str, size: f32, rect: (f32, f32, f32, f32)) {
    use crate::sheets_fill::measure;
    if text.is_empty() {
        return;
    }
    let (rx, ry, rw, rh) = rect;
    let em = size * 100.0 / 72.0;
    let pad = em / 6.0;
    let per_line = measure::line_height(font, size, false) * 100.0 / 96.0;
    let asc = measure::ascent(font, false) * size;
    // A box with no width (or no height) doesn't limit the text that way, as GDI+ lays it out.
    let width96 = if rw > 0.0 { rw * 0.96 } else { f32::MAX / 4.0 };
    // GDI+ puts at least one character on a line however narrow the box.
    let mut lines: Vec<usize> = measure::line_lengths(text, font, size, false, width96).into_iter().filter(|n| *n > 0).collect();
    if lines.is_empty() {
        lines.push(text.chars().count());
    }
    let fit = if rh > 0.0 { ((rh / per_line).floor() as usize).max(1) } else { usize::MAX };
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    let mut start = 0usize;
    for (k, n) in lines.iter().copied().enumerate() {
        if k >= fit {
            break;
        }
        let n = if k + 1 == fit && start + n < total {
            let rest: String = chars[start..].iter().collect();
            measure::fit_chars(&rest, font, size, false, width96).max(1)
        } else {
            n
        };
        let sub: String = chars[start..(start + n).min(total)].iter().collect::<String>().replace("\r\n", "").replace(['\r', '\n'], "").replace('\t', "    ");
        start += n;
        if sub.trim().is_empty() {
            continue;
        }
        let adv = measure::gdi_advances(&sub, font, size, false);
        ops.push(Op::Text(TextRun {
            x: pt(rx + pad),
            y: pt(ry + per_line * k as f32) + asc,
            size,
            font: font.to_string(),
            bold: false,
            color: [0, 0, 0],
            text: sub,
            clip: (rw > 0.0 && rh > 0.0).then(|| [pt(rx), pt(ry), pt(rw), pt(rh)]),
            advances: Some(adv),
        }));
    }
}

/// The 1500 form's background picture (24.3's own resource). The ADA forms' pictures come from 24.3's closed
/// library and aren't included; those forms print without their background, as on pre-printed paper.
pub const FORM_1500_02_12_GIF: &[u8] = include_bytes!("../assets/claimforms/1500_02_12.gif");

impl Session {
    /// The claim forms with their items (ClaimForms / ClaimFormItems caches).
    pub fn claim_form_load(&mut self, claim_form_num: i64) -> Result<Option<Form>> {
        let Some(form) = self.db.select_one::<ClaimForm>(claim_form_num)? else { return Ok(None) };
        let items = self.db.select::<ClaimFormItem>("WHERE ClaimFormNum = ? ORDER BY ImageFileName DESC", (claim_form_num,))?;
        Ok(Some(Form { form, items }))
    }

    /// A blank claim on the practice's default claim form (DoPrintBlank).
    pub fn claim_print_blank(&mut self) -> Result<Prepared> {
        let num: i64 = self.db.pref("DefaultClaimForm")?.unwrap_or_default().parse().unwrap_or(0);
        let Some(form) = self.claim_form_load(num)? else {
            return fail("No default claim form set.  Set a default in Setup | Family / Insurance | Claim Forms.");
        };
        Ok(Prepared::blank(form))
    }

    /// TryFillDisplayStrings' loading for a claim: the claim's form (the claim's own, else its plan's) unless `form`
    /// is given.
    pub fn claim_print_prepare(&mut self, claim_num: i64, form: Option<Form>) -> Result<Prepared> {
        let Some(claim) = self.db.select_one::<Claim>(claim_num)? else { return fail("Claim has been deleted by another user.") };
        let pat_num = claim.pat_num;
        let pat = self.db.select_one::<Patient>(pat_num)?.unwrap_or_default();
        let fam: Vec<Patient> = self.db.select("WHERE Guarantor = ?", (pat.guarantor,))?;
        let fam_nums: Vec<i64> = fam.iter().map(|p| p.pat_num).collect();
        let mut subs: Vec<InsSub> = vec![];
        for n in &fam_nums {
            subs.extend(self.db.select::<InsSub>("WHERE Subscriber = ?", (*n,))?);
        }
        let pat_plans = self.db.select::<PatPlan>("WHERE PatNum = ? ORDER BY Ordinal", (claim.pat_num,))?;
        let mut fam_pat_plans: Vec<PatPlan> = vec![];
        for n in &fam_nums {
            fam_pat_plans.extend(self.db.select::<PatPlan>("WHERE PatNum = ?", (*n,))?);
        }
        for pp in &fam_pat_plans {
            if !subs.iter().any(|s| s.ins_sub_num == pp.ins_sub_num) {
                if let Some(s) = self.db.select_one::<InsSub>(pp.ins_sub_num)? {
                    subs.push(s);
                }
            }
        }
        let mut plans: Vec<InsPlan> = vec![];
        for s in &subs {
            if !plans.iter().any(|p| p.plan_num == s.plan_num) {
                if let Some(p) = self.db.select_one::<InsPlan>(s.plan_num)? {
                    plans.push(p);
                }
            }
        }
        let get_plan = |db: &mut cd_db::Db, num: i64, plans: &[InsPlan]| -> Result<InsPlan> {
            if let Some(p) = plans.iter().find(|p| p.plan_num == num) {
                return Ok(p.clone());
            }
            Ok(db.select_one::<InsPlan>(num)?.unwrap_or_default())
        };
        let plan2 = if claim.plan_num2 == 0 { InsPlan::default() } else { get_plan(&mut self.db, claim.plan_num2, &plans)? };
        let sub2 = subs.iter().find(|s| s.ins_sub_num == claim.ins_sub_num2).cloned().unwrap_or_default();
        let carrier2 = if plan2.plan_num != 0 { self.db.select_one::<Carrier>(plan2.carrier_num)?.unwrap_or_default() } else { Carrier::default() };
        let sub = match subs.iter().find(|s| s.ins_sub_num == claim.ins_sub_num) {
            Some(s) => s.clone(),
            None => self.db.select_one::<InsSub>(claim.ins_sub_num)?.unwrap_or_default(),
        };
        let plan = get_plan(&mut self.db, claim.plan_num, &plans)?;
        let clinics_on = self.clinics_on()?;
        let clinic = if clinics_on { self.db.select_one::<Clinic>(claim.clinic_num)? } else { None };
        let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.unwrap_or_default();
        // 24.3 stops with an error here when the subscriber is missing (its message for that is commented out); this
        // program says so instead.
        let Some(subscriber) = self.db.select_one::<Patient>(sub.subscriber)? else {
            return fail("Insurance Plan attached to Claim does not have a valid Subscriber.  Run Database Maintenance (Tools): InsSubInvalidSubscriber.");
        };
        let other_subscriber = if plan2.plan_num != 0 { self.db.select_one::<Patient>(sub2.subscriber)?.unwrap_or_default() } else { Patient::default() };
        let referral = if claim.referring_prov > 0 { self.db.select_one::<Referral>(claim.referring_prov)? } else { None };
        let procs = self.db.select::<Procedure>("WHERE PatNum = ? ORDER BY ProcDate", (pat_num,))?;
        let tooth_initials = self.db.select::<ToothInitial>("WHERE PatNum = ?", (pat_num,))?;
        let claim_procs_for_pat = self.db.select::<ClaimProc>("WHERE PatNum = ?", (claim.pat_num,))?;
        let mut for_claim = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (claim.claim_num,))?;
        // OrderBy(LineNumber).ThenBy(Status==Supplemental): stable.
        for_claim.sort_by_key(|c| (c.line_number, c.status == ClaimProcStatus::Supplemental));
        let mut claim_procs: Vec<ClaimProc> = vec![];
        for cp in &for_claim {
            if cp.proc_num == 0 || claim_procs.iter().any(|x| x.proc_num == cp.proc_num) {
                continue;
            }
            claim_procs.push(cp.clone());
        }
        let mut date_signature = chrono::Local::now().date_naive();
        if let Some(first) = claim_procs.first() {
            date_signature = first.proc_date;
        }
        if chrono::Datelike::year(&claim.date_sent) > 1860 {
            date_signature = claim.date_sent;
        }
        let code_list = self.db.select::<ProcedureCode>("", ())?;
        let codes: HashMap<i64, ProcedureCode> = code_list.into_iter().map(|c| (c.code_num, c)).collect();
        let proc_of = |num: i64| procs.iter().find(|p| p.proc_num == num).cloned().unwrap_or_default();
        // ToothInitials.GetMissingOrHiddenTeeth, less those an extraction on this claim makes missing.
        let mut missing: Vec<String> = vec![];
        for t in &tooth_initials {
            if (t.initial_type == ToothInitialType::Missing || t.initial_type == ToothInitialType::Hidden)
                && crate::estimates::tooth::is_valid(&t.tooth_num)
                && !is_super_num(&t.tooth_num)
                && !missing.contains(&t.tooth_num)
            {
                missing.push(t.tooth_num.clone());
            }
        }
        for j in (0..missing.len()).rev() {
            for cp in &claim_procs {
                let pr = proc_of(cp.proc_num);
                let code = codes.get(&pr.code_num).cloned().unwrap_or_default();
                if code.paint_type == ToothPaintingType::Extraction && pr.tooth_num == missing[j] {
                    missing.remove(j);
                    break;
                }
            }
        }
        let mut diagnoses: [String; 4] = Default::default();
        for cp in &claim_procs {
            let pr = proc_of(cp.proc_num);
            if pr.diagnostic_code.is_empty() || pr.icd_version == 9 {
                continue;
            }
            for d in diagnoses.iter_mut() {
                if *d == pr.diagnostic_code {
                    break;
                }
                if d.is_empty() {
                    *d = pr.diagnostic_code.clone();
                    break;
                }
            }
        }
        // Procedures.GetProcsFromClaimProcs: the claim's procedures as the database returns them.
        let claim_proc_procs: Vec<Procedure> = if claim_procs.is_empty() {
            vec![]
        } else {
            let nums = claim_procs.iter().map(|c| c.proc_num.to_string()).collect::<Vec<_>>().join(",");
            self.db.select::<Procedure>(&format!("WHERE ProcNum IN ({nums})"), ())?
        };
        let (all_diagnoses, _) = crate::x837::unique_diagnoses(&claim_proc_procs, true);
        let (_, dx_versions) = crate::x837::unique_diagnoses(&claim_proc_procs, false);
        let hide_schools = self.db.pref("EasyHideDentalSchools")?.as_deref() == Some("1");
        let providers: Vec<Provider> = self.db.select("", ())?;
        let providers = if hide_schools {
            let mut p = providers;
            p.sort_by_key(|x| x.item_order);
            p
        } else {
            providers
        };
        let first = providers.first().cloned().unwrap_or_default();
        let prov_treat = providers.iter().find(|p| p.prov_num == claim.prov_treat).cloned().unwrap_or_else(|| first.clone());
        let prov_bill = providers.iter().find(|p| p.prov_num == claim.prov_bill).cloned().unwrap_or_else(|| first.clone());
        let clinic_num = clinic.as_ref().map_or(0, |c| c.clinic_num);
        let prov_clinics = self.db.select::<ProviderClinic>("", ())?;
        let pc = |prov: i64| {
            prov_clinics.iter().find(|x| x.prov_num == prov && x.clinic_num == clinic_num).or_else(|| prov_clinics.iter().find(|x| x.prov_num == prov && x.clinic_num == 0)).cloned()
        };
        let prov_clinic_treat = pc(prov_treat.prov_num);
        let prov_clinic_bill = pc(prov_bill.prov_num);
        let form = match form {
            Some(f) => Some(f),
            None => {
                let num = if claim.claim_form > 0 { claim.claim_form } else { plan.claim_form_num };
                self.claim_form_load(num)?
            }
        };
        let Some(form) = form else { return fail("Could not retrieve claim form.\r\nClosing form.  Reopen and try again.") };
        let prefs: HashMap<String, String> = self.db.rows("SELECT PrefName, ValueString FROM preference", ())?.into_iter().map(|r| (r[0].as_str().to_string(), r[1].as_str().to_string())).collect();
        let assign_ben_clinic_pref = !self.db.rows("SELECT 1 FROM clinicpref WHERE PrefName = 'InsDefaultAssignBen' AND ClinicNum = ?", (claim.clinic_num,))?.is_empty();
        let employers = self.db.select::<Employer>("", ())?;
        let employer_name = employers.iter().find(|e| e.employer_num == plan.employer_num).map(|e| e.emp_name.clone()).unwrap_or_default();
        let srp_group = self.db.select::<CodeGroup>("WHERE CodeGroupFixed = ?", (EnumCodeGroupFixed::SRP.0,))?;
        // ProcedureCodes.GetCodeNumsForCodeGroupFixed(SRP).
        let srp_codes: Vec<i64> = match srp_group.first() {
            Some(g) => {
                let list = crate::family::expand_codes(&g.proc_codes);
                codes.values().filter(|c| list.contains(&c.proc_code)).map(|c| c.code_num).collect()
            }
            None => vec![],
        };
        let val_codes = self.db.select::<ClaimValCodeLog>("WHERE ClaimNum = ?", (claim.claim_num,))?;
        let val_amount_23 = self.db.rows("SELECT IFNULL(SUM(ValAmount),0) FROM claimvalcodelog WHERE ClaimNum = ? AND ValCode = '23'", (claim.claim_num,))?[0][0].as_f64();
        let cond_codes = self.db.select::<ClaimCondCodeLog>("WHERE ClaimNum = ?", (claim.claim_num,))?.into_iter().next();
        let insured_name = crate::statements::name_fl_formal(&subscriber);
        Ok(Prepared {
            form,
            blank: false,
            prov_idents: self.db.select("", ())?,
            filing_codes: self.db.select("", ())?,
            specialties: self.db.select("WHERE Category = ?", (DefCat::ProviderSpecialties.0,))?,
            claim,
            pat,
            subscriber,
            other_subscriber,
            sub,
            sub2,
            plan,
            plan2,
            carrier,
            carrier2,
            clinic,
            referral,
            procs,
            claim_procs,
            claim_procs_for_claim: for_claim,
            claim_procs_for_pat,
            pat_plans,
            plans,
            missing_teeth: missing,
            diagnoses,
            all_diagnoses,
            dx_versions,
            date_signature,
            prov_treat,
            prov_bill,
            prov_clinic_treat,
            prov_clinic_bill,
            providers,
            codes,
            employer_name,
            employers,
            prefs,
            assign_ben_clinic_pref,
            srp_codes,
            val_codes,
            val_amount_23,
            cond_codes,
            insured_name,
        })
    }

    /// The background picture for an item: 24.3's 1500 picture, or a file in the A to Z folder (other pictures 24.3
    /// takes from its closed library are left out).
    pub fn claim_form_background(&mut self) -> Box<dyn Fn(&ClaimFormItem) -> Option<std::sync::Arc<image::RgbaImage>>> {
        let folder = match self.image_storage() {
            Ok(crate::images::Storage::LocalAtoZ(Some(p))) => Some(p),
            _ => None,
        };
        Box::new(move |item: &ClaimFormItem| {
            let name = item.image_file_name.as_str();
            match name {
                "1500_02_12.gif" => image::load_from_memory(FORM_1500_02_12_GIF).ok().map(|i| std::sync::Arc::new(i.to_rgba8())),
                "ADA2006.gif" | "ADA2012.gif" | "ADA2012_J430D.gif" | "ADA2018_J432.gif" | "ADA2019_J430.gif" | "ADA2024_J430.gif" | "DC-217.gif" => None,
                _ => {
                    let folder = folder.as_ref()?;
                    let path = crate::images::combine(&[folder, name]);
                    image::open(&path).ok().map(|i| std::sync::Arc::new(i.to_rgba8()))
                }
            }
        })
    }

    /// Every page of a prepared claim.
    pub fn claim_print_doc(&mut self, p: &Prepared) -> Doc {
        let bg = self.claim_form_background();
        let pages = (0..p.page_count()).map(|k| draw_page(&p.form, &p.page_strings(k), &*bg)).collect();
        Doc { pages }
    }

    /// The claim as a PDF.
    pub fn claim_print_pdf(&mut self, p: &Prepared) -> Vec<u8> {
        let doc = self.claim_print_doc(p);
        crate::sheets_print::pdf::write(&doc, "Claim")
    }

    /// The print job's description: "Claim from {date of service} printed".
    pub fn claim_print_text(p: &Prepared) -> String {
        format!("Claim from {} printed", netfmt::short(p.claim.date_service))
    }

    /// After a claim prints from the Claim Edit window (ButPrint_Click): sent or printed (status and date, the
    /// ClaimPrinted etrans) unless the user may not change a sent claim, then the ClaimSend log entry with the time the
    /// claim was last changed before. `sec_date_t_edit`: the claim's SecDateTEdit before the window saved it.
    pub fn claim_printed_from_edit(&mut self, claim_num: i64, mark_sent: bool, sec_date_t_edit: chrono::NaiveDateTime) -> Result<()> {
        let claim = self.db.select_one::<Claim>(claim_num)?.unwrap_or_default();
        if mark_sent {
            self.set_claim_sent_or_printed(claim.claim_num, &claim.claim_status, claim.pat_num, 0, EtransType::ClaimPrinted, 0)?;
        }
        crate::security_log::write_full(&mut self.db, &self.user, EnumPermType::ClaimSend, claim.pat_num, "Claim printed from Claim Edit window.", claim.claim_num, sec_date_t_edit)
    }

    /// After the claim preview's Print (butPrint_Click): sent or printed, and the log entry.
    pub fn claim_printed_from_preview(&mut self, claim_num: i64) -> Result<()> {
        let claim = self.db.select_one::<Claim>(claim_num)?.unwrap_or_default();
        self.set_claim_sent_or_printed(claim.claim_num, &claim.claim_status, claim.pat_num, 0, EtransType::ClaimPrinted, 0)?;
        crate::security_log::write_full(&mut self.db, &self.user, EnumPermType::ClaimSend, claim.pat_num, "Claim printed from Claim Preview window.", claim.claim_num, claim.sec_date_t_edit)
    }

    /// One claim of Send Claims' Print (toolBarButPrint_Click), after it printed: sent or printed, then whether it was
    /// received as no payment (24.3 then offers to make the next claim).
    pub fn claim_printed_from_queue(&mut self, claim_num: i64, claim_status: &str, pat_num: i64) -> Result<bool> {
        self.set_claim_sent_or_printed(claim_num, claim_status, pat_num, 0, EtransType::ClaimPrinted, 0)?;
        self.receive_as_no_payment_if_needed(claim_num)
    }

    /// Claims.ReceiveAsNoPaymentIfNeeded, after a preview printed the claim (Send Claims then offers the next claim).
    pub fn claim_print_receive_if_needed(&mut self, claim_num: i64) -> Result<bool> {
        self.receive_as_no_payment_if_needed(claim_num)
    }

    /// The Claim Edit window's Preview log entry (before the claim is saved and previewed): under ClaimSentEdit when
    /// the claim was sent or received when the window opened, else ClaimEdit.
    pub fn claim_preview_log(&mut self, claim_num: i64, status_on_open: &str) -> Result<()> {
        let claim = self.db.select_one::<Claim>(claim_num)?.unwrap_or_default();
        let pat = self.db.select_one::<Patient>(claim.pat_num)?.unwrap_or_default();
        let perm = if status_on_open == "S" || status_on_open == "R" { EnumPermType::ClaimSentEdit } else { EnumPermType::ClaimEdit };
        crate::security_log::write_full(&mut self.db, &self.user, perm, claim.pat_num, &format!("Claim Previewed for {},{}", pat.l_name, pat.f_name), claim.claim_num, claim.sec_date_t_edit)
    }
}

/// Tooth.IsSuperNum.
fn is_super_num(t: &str) -> bool {
    let b = t.as_bytes();
    if b.len() == 2 && (b'A'..=b'T').contains(&b[0]) && b[1] == b'S' {
        return true;
    }
    match t.parse::<i64>() {
        Ok(n) => (51..=82).contains(&n),
        Err(_) => false,
    }
}

impl Prepared {
    /// A blank form (Send Claims' Blank): every field empty, one page.
    pub fn blank(form: Form) -> Prepared {
        Prepared {
            form,
            blank: true,
            claim: Claim::default(),
            pat: Patient::default(),
            subscriber: Patient::default(),
            other_subscriber: Patient::default(),
            sub: InsSub::default(),
            sub2: InsSub::default(),
            plan: InsPlan::default(),
            plan2: InsPlan::default(),
            carrier: Carrier::default(),
            carrier2: Carrier::default(),
            clinic: None,
            referral: None,
            procs: vec![],
            claim_procs: vec![],
            claim_procs_for_claim: vec![],
            claim_procs_for_pat: vec![],
            pat_plans: vec![],
            plans: vec![],
            missing_teeth: vec![],
            diagnoses: Default::default(),
            all_diagnoses: vec![],
            dx_versions: vec![],
            date_signature: cd_model::table::MIN_DATE,
            prov_treat: Provider::default(),
            prov_bill: Provider::default(),
            prov_clinic_treat: None,
            prov_clinic_bill: None,
            providers: vec![],
            prov_idents: vec![],
            codes: HashMap::new(),
            filing_codes: vec![],
            specialties: vec![],
            employer_name: String::new(),
            employers: vec![],
            prefs: HashMap::new(),
            assign_ben_clinic_pref: false,
            srp_codes: vec![],
            val_codes: vec![],
            val_amount_23: 0.0,
            cond_codes: None,
            insured_name: String::new(),
        }
    }

    pub fn claim(&self) -> &Claim {
        &self.claim
    }

    pub fn is_blank(&self) -> bool {
        self.blank
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_ranges() {
        let item = |n: &str| ClaimFormItem { field_name: n.into(), ..Default::default() };
        assert_eq!(lines_per_page(&[item("P1Fee"), item("P10Fee"), item("P3Code")]), 10);
        assert_eq!(lines_per_page(&[item("P1Code"), item("P6Code")]), 6);
        assert_eq!(lines_per_page(&[item("PatientDOB")]), 10);
        assert_eq!(remove_tooth_range_format("1-3,20"), vec!["1", "2", "3", "20"]);
        assert_eq!(remove_tooth_range_format("5"), vec!["5"]);
        assert!(right_aligned("P7Fee") && !right_aligned("P7Code"));
    }
}
