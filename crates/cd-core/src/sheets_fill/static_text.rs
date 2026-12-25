//! SheetFiller.GetStaticTextReplacements: the values of [name] tags in static text, loaded as StaticTextData loads
//! them (only what the sheet's tags depend on).
use crate::claims::ClaimKind;
use crate::estimates::InsData;
use crate::format::{currency, interval, name_fl, name_lf, short_date, short_date_raw, short_time};
use crate::ins_hist::{is_frequency_limitation, renew_date, ClaimProcHist};
use crate::{Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime};

/// Tags 24.3 knows that this program does not fill. patientPortalCredentials makes new portal log-ins.
pub const STATIC_NOT_BUILT: &[&str] = &["patientPortalCredentials"];

fn has(tags: &[String], any: &[&str]) -> bool {
    tags.iter().any(|t| any.contains(&t.as_str()))
}

/// PatPlans.GetOrdinal for Medical: the first medical plan's ordinal.
fn medical_ordinal(data: &InsData) -> i64 {
    let mut pps: Vec<&PatPlan> = data.pat_plans.iter().collect();
    pps.sort_by_key(|p| p.ordinal);
    for pp in pps {
        let sub = data.sub(pp.ins_sub_num);
        if data.plan(sub.plan_num).is_some_and(|p| p.is_medical) {
            return pp.ordinal as i64;
        }
    }
    0
}

fn applies(b: &Benefit, plan_num: i64, pat_plan_num: i64) -> bool {
    !(b.plan_num == 0 && b.pat_plan_num != pat_plan_num) && !(b.pat_plan_num == 0 && b.plan_num != plan_num)
}

/// CovCats.GetEbenCat (among the categories shown).
fn eben_cat(data: &InsData, cov_cat_num: i64) -> EbenefitCategory {
    data.cov_cats.iter().filter(|c| !c.is_hidden).find(|c| c.cov_cat_num == cov_cat_num).map_or(EbenefitCategory::None, |c| c.ebenefit_cat)
}

fn general(data: &InsData, b: &Benefit) -> bool {
    b.cov_cat_num == 0 || matches!(eben_cat(data, b.cov_cat_num), EbenefitCategory::General | EbenefitCategory::None)
}

/// Benefits.GetAnnualMaxDisplay (individual).
fn annual_max(data: &InsData, plan_num: i64, pat_plan_num: i64) -> f64 {
    annual_max_at(data, plan_num, pat_plan_num, BenefitCoverageLevel::Individual)
}

/// Benefits.GetAnnualMaxDisplay for individual or family (isFam).
pub(crate) fn annual_max_at(data: &InsData, plan_num: i64, pat_plan_num: i64, level: BenefitCoverageLevel) -> f64 {
    let mut m: Vec<&Benefit> = data
        .benefits
        .iter()
        .filter(|b| {
            applies(b, plan_num, pat_plan_num)
                && b.benefit_type == InsBenefitType::Limitations
                && b.quantity_qualifier == BenefitQuantity::None
                && matches!(b.time_period, BenefitTimePeriod::CalendarYear | BenefitTimePeriod::ServiceYear)
                && b.coverage_level == level
                && b.code_num == 0
                && general(data, b)
        })
        .collect();
    if m.is_empty() {
        return -1.0;
    }
    // OrderBy(CovCatNum!=0).ThenBy(MonetaryAmt): a stable sort.
    m.sort_by(|a, b| (a.cov_cat_num != 0).cmp(&(b.cov_cat_num != 0)).then(a.monetary_amt.partial_cmp(&b.monetary_amt).unwrap_or(std::cmp::Ordering::Equal)));
    m[0].monetary_amt
}

/// Benefits.GetDeductGeneralDisplay (individual).
fn deductible(data: &InsData, plan_num: i64, pat_plan_num: i64) -> f64 {
    deductible_at(data, plan_num, pat_plan_num, BenefitCoverageLevel::Individual)
}

/// Benefits.GetDeductGeneralDisplay for a coverage level.
pub(crate) fn deductible_at(data: &InsData, plan_num: i64, pat_plan_num: i64, level: BenefitCoverageLevel) -> f64 {
    data.benefits
        .iter()
        .filter(|b| {
            applies(b, plan_num, pat_plan_num)
                && b.benefit_type == InsBenefitType::Deductible
                && b.quantity_qualifier == BenefitQuantity::None
                && matches!(b.time_period, BenefitTimePeriod::CalendarYear | BenefitTimePeriod::ServiceYear)
                && b.coverage_level == level
                && b.code_num == 0
                && b.code_group_num == 0
                && general(data, b)
        })
        .map(|b| b.monetary_amt)
        .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))))
        .unwrap_or(-1.0)
}

/// Benefits.LimitationExistsNotGeneral.
fn limitation_not_general(data: &InsData, plan_num: i64, pat_plan_num: i64, code: &str) -> bool {
    let code_num = data.codes.values().find(|c| c.proc_code == code).map_or(0, |c| c.code_num);
    for b in &data.benefits {
        if !applies(b, plan_num, pat_plan_num) || b.benefit_type != InsBenefitType::Limitations || b.quantity_qualifier != BenefitQuantity::None {
            continue;
        }
        if !matches!(b.time_period, BenefitTimePeriod::CalendarYear | BenefitTimePeriod::ServiceYear | BenefitTimePeriod::Lifetime) {
            continue;
        }
        if b.code_num != 0 && b.code_num == code_num {
            return true;
        }
        if b.cov_cat_num != 0 {
            if matches!(eben_cat(data, b.cov_cat_num), EbenefitCategory::General | EbenefitCategory::None) {
                continue;
            }
            if data.in_spans(code, b.cov_cat_num) {
                return true;
            }
        }
        if b.code_group_num != 0 && data.in_code_group(code, b.code_group_num) {
            return true;
        }
    }
    false
}

struct Year {
    renew: NaiveDate,
    stop: NaiveDate,
}

fn year(plan: &InsPlan, today: NaiveDate) -> Year {
    let renew = renew_date(today, plan.month_renew as u8, today);
    let stop = renew.with_year(renew.year() + 1).unwrap_or(renew);
    Year { renew, stop }
}

/// InsPlans.GetDedUsedDisplay (individual).
fn ded_used(hist: &[ClaimProcHist], plan: &InsPlan, pat_num: i64, today: NaiveDate) -> f64 {
    let y = year(plan, today);
    hist.iter().filter(|h| h.plan_num == plan.plan_num && h.claim_num != -1 && h.proc_date < y.stop && h.proc_date >= y.renew && h.pat_num == pat_num).map(|h| h.deduct).sum()
}

/// InsPlans.GetDedRemainDisplay: the individual deductible less what the patient's history used of it this benefit
/// year, no more than the family's remainder when the plan has a family deductible; never negative.
pub(crate) fn ded_remain(hist: &[ClaimProcHist], plan: &InsPlan, pat_num: i64, ded: f64, ded_fam: f64, today: NaiveDate) -> f64 {
    let y = year(plan, today);
    let (mut ind, mut fam) = (ded, ded_fam);
    for h in hist {
        if h.plan_num != plan.plan_num || h.claim_num == -1 || h.proc_date >= y.stop || h.proc_date < y.renew {
            continue;
        }
        fam -= h.deduct;
        if h.pat_num == pat_num {
            ind -= h.deduct;
        }
    }
    if ded_fam >= 0.0 {
        return 0f64.max(ind.min(fam));
    }
    0f64.max(ind)
}

/// InsPlans.GetPendingDisplay.
pub(crate) fn pending(data: &InsData, hist: &[ClaimProcHist], plan: &InsPlan, pat_plan_num: i64, pat_num: i64, sub_num: i64, today: NaiveDate) -> f64 {
    let y = year(plan, today);
    let mut v = 0.0;
    for h in hist {
        if limitation_not_general(data, plan.plan_num, pat_plan_num, &h.str_proc_code) {
            continue;
        }
        if h.plan_num == plan.plan_num && h.ins_sub_num == sub_num && h.claim_num != -1 && h.proc_date < y.stop && h.proc_date >= y.renew && h.status == ClaimProcStatus::NotReceived && h.pat_num == pat_num {
            v += h.amount;
        }
    }
    v
}

/// InsPlans.GetInsUsedDisplay.
pub(crate) fn ins_used(data: &InsData, hist: &[ClaimProcHist], plan: &InsPlan, pat_plan_num: i64, pat_num: i64, sub_num: i64, today: NaiveDate) -> f64 {
    let y = year(plan, today);
    let mut v = 0.0;
    for h in hist {
        if h.plan_num != plan.plan_num || h.ins_sub_num != sub_num || h.claim_num == -1 || h.proc_date >= y.stop || h.proc_date < y.renew || h.pat_num != pat_num {
            continue;
        }
        if limitation_not_general(data, plan.plan_num, pat_plan_num, &h.str_proc_code) {
            continue;
        }
        if matches!(h.status, ClaimProcStatus::Received | ClaimProcStatus::Adjustment | ClaimProcStatus::Supplemental) {
            v += h.amount;
        }
    }
    v
}

/// Benefits.IsFrequencyLimitationForCodeGroupFixed with no PatPlan and no quantity required.
fn fixed_group_frequency(data: &InsData, b: &Benefit, fixed: EnumCodeGroupFixed) -> bool {
    let Some(group) = data.code_groups.iter().find(|g| !g.is_hidden && g.code_group_fixed == fixed) else { return false };
    if b.code_group_num != group.code_group_num && !data.code_nums_for_proc_codes(&group.proc_codes).contains(&b.code_num) {
        return false;
    }
    if b.pat_plan_num > 0 {
        return false;
    }
    is_frequency_limitation(b, false)
}

/// Benefits.GetFrequencyDisplay (GetFrequencyString), before the TrimEnd the caller does.
fn frequency(data: &InsData, fixed: EnumCodeGroupFixed, plan_num: i64) -> String {
    let Some(b) = data.benefits.iter().find(|b| b.plan_num == plan_num && fixed_group_frequency(data, b, fixed)) else { return String::new() };
    let q = b.quantity;
    let s = match b.quantity_qualifier {
        BenefitQuantity::Months if q == 1 => "Once every month.".to_string(),
        BenefitQuantity::Months => format!("Once every {q} months."),
        BenefitQuantity::Years if q == 1 => "Once every year.".to_string(),
        BenefitQuantity::Years => format!("Once every {q} years."),
        BenefitQuantity::NumberOfServices if b.time_period == BenefitTimePeriod::NumberInLast12Months => {
            if q == 1 { "Once in the last 12 months.".to_string() } else { format!("{q} times in the last 12 months.") }
        }
        _ if q == 1 => "Once per year.".to_string(),
        _ => format!("{q} times per year."),
    };
    s
}

/// One plan's insurance texts (the primary or secondary block of GetStaticTextReplacements).
#[derive(Default)]
struct Ins {
    annual_max: String,
    deductible: String,
    deductible_used: String,
    pending: String,
    used: String,
    remaining: String,
    percentages: String,
    freq_bw: String,
    freq_exams: String,
    freq_pano: String,
    group_name: String,
    group_num: String,
    carrier_name: String,
    carrier_address: String,
    carrier_csz: String,
    employer: String,
}

fn ord_sub(data: &InsData, ordinal: i64) -> i64 {
    data.pat_plans.iter().find(|p| p.ordinal as i64 == ordinal).map_or(0, |p| p.ins_sub_num)
}

impl Session {
    fn plan_or_db(&mut self, data: &InsData, plan_num: i64) -> Result<Option<InsPlan>> {
        if plan_num == 0 {
            return Ok(None);
        }
        if let Some(p) = data.plans.iter().rev().find(|p| p.plan_num == plan_num) {
            return Ok(Some(p.clone()));
        }
        Ok(self.db.select_one::<InsPlan>(plan_num)?)
    }

    fn sub_or_db(&mut self, data: &InsData, sub_num: i64) -> Result<InsSub> {
        if sub_num == 0 {
            return Ok(InsSub::default());
        }
        if let Some(s) = data.subs.iter().rev().find(|s| s.ins_sub_num == sub_num) {
            return Ok(s.clone());
        }
        Ok(self.db.select_one::<InsSub>(sub_num)?.unwrap_or_default())
    }

    #[allow(clippy::too_many_arguments)]
    fn ins_block(&mut self, data: &InsData, hist: &[ClaimProcHist], plan: &InsPlan, pat_plan_num: i64, sub_num: i64, pat_num: i64, today: NaiveDate) -> Result<Ins> {
        let mut i = Ins { group_name: plan.group_name.clone(), group_num: plan.group_num.clone(), ..Default::default() };
        let carrier = self.db.select_one::<Carrier>(plan.carrier_num)?.unwrap_or_default();
        i.carrier_name = carrier.carrier_name.clone();
        i.carrier_address = carrier.address.clone();
        if !carrier.address2.is_empty() {
            i.carrier_address += &format!(", {}", carrier.address2);
        }
        i.carrier_csz = format!("{}, {}  {}", carrier.city, carrier.state, carrier.zip);
        let max = annual_max(data, plan.plan_num, pat_plan_num);
        let mut remain = -1.0;
        if max != -1.0 {
            i.annual_max = currency(max);
            remain = max;
        }
        let ded = deductible(data, plan.plan_num, pat_plan_num);
        if ded != -1.0 {
            i.deductible = currency(ded);
        }
        i.deductible_used = currency(ded_used(hist, plan, pat_num, today));
        let pend = pending(data, hist, plan, pat_plan_num, pat_num, sub_num, today);
        i.pending = currency(pend);
        if remain != -1.0 {
            remain -= pend;
        }
        let used = ins_used(data, hist, plan, pat_plan_num, pat_num, sub_num, today);
        i.used = currency(used);
        if remain != -1.0 {
            remain -= used;
            i.remaining = currency(remain);
        }
        for b in data.benefits.iter().filter(|b| b.plan_num == plan.plan_num && b.benefit_type == InsBenefitType::CoInsurance) {
            if !i.percentages.is_empty() {
                i.percentages += ",  ";
            }
            let desc = data.cov_cats.iter().find(|c| c.cov_cat_num == b.cov_cat_num).map(|c| c.description.clone()).unwrap_or_default();
            i.percentages += &format!("{desc} {}%", b.percent);
        }
        i.freq_bw = frequency(data, EnumCodeGroupFixed::BW, plan.plan_num);
        i.freq_exams = frequency(data, EnumCodeGroupFixed::Exam, plan.plan_num);
        i.freq_pano = frequency(data, EnumCodeGroupFixed::PanoFMX, plan.plan_num);
        i.employer = self.db.select_one::<Employer>(plan.employer_num)?.map(|e| e.emp_name).unwrap_or_default();
        Ok(i)
    }

    /// Procedures.GetToothAndSurfForCodeNum with the tooth (as Procedures.GetDescription shows it).
    pub(crate) fn tooth_and_surf_pub(&mut self, code: &ProcedureCode, surf: &str, tooth: &str) -> Result<String> {
        self.tooth_and_surf(code, surf, tooth, true)
    }

    /// Procedures.GetToothAndSurfForCodeNum.
    fn tooth_and_surf(&mut self, code: &ProcedureCode, surf: &str, tooth: &str, with_tooth: bool) -> Result<String> {
        let nomen: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let disp = |t: &str| if t.is_empty() || nomen == 0 { t.to_string() } else { crate::tooth_chart::display_graphic(t, nomen) };
        Ok(match code.treat_area {
            TreatmentArea::Surf => {
                let mut s = if with_tooth { format!("#{}-", disp(tooth)) } else { String::new() };
                s += surf;
                s
            }
            TreatmentArea::Tooth if with_tooth => format!("#{}-", disp(tooth)),
            TreatmentArea::Quad | TreatmentArea::Arch => format!("{surf}-"),
            TreatmentArea::Sextant => format!("S{surf}-"),
            _ => String::new(),
        })
    }

    /// SheetFiller.GetStaticTextReplacements for a patient (aptNum 0 when the sheet has no appointment).
    pub fn static_values(&mut self, tags: &[String], pat: &Patient, apt_num: i64) -> Result<Vec<(String, String)>> {
        let now = chrono::Local::now().naive_local();
        let today = now.date();
        let family = self.db.select::<Patient>("WHERE Guarantor = ? ORDER BY (PatNum <> Guarantor), Birthdate", (pat.guarantor,))?;
        let guar_row = family.first().cloned().or(self.db.select_one::<Patient>(pat.guarantor)?);
        let fam0 = family.first().cloned().unwrap_or_default();
        let yes_no = |b: bool| if b { "Yes".to_string() } else { "No".to_string() };

        // PatNote, only when a tag needs it (the refresh makes missing rows).
        let note_tags = ["famFinNote", "medicalSummary", "serviceNote", "treatmentNote", "genderHeShe", "genderheshe", "genderHimHer", "genderhimher", "genderHimselfHerself", "genderhimselfherself", "genderHisHer", "genderhisher", "genderHisHers", "genderhishers"];
        let mut note = PatientNote::default();
        if has(tags, &note_tags) {
            self.patient_note_rows(pat.pat_num, pat.guarantor)?;
            note = self.db.select_one::<PatientNote>(pat.pat_num)?.unwrap_or_default();
            if pat.pat_num != pat.guarantor {
                note.fam_financial = self.db.select_one::<PatientNote>(pat.guarantor)?.map(|n| n.fam_financial).unwrap_or_default();
            }
        }

        // Pronouns.
        let show_pronouns = self.db.pref("ShowPreferredPronounsForPats")?.as_deref() == Some("1");
        let pronoun = if show_pronouns && note.pronoun != PronounPreferred::None {
            note.pronoun
        } else {
            match pat.gender {
                PatientGender::Male => PronounPreferred::HeHim,
                PatientGender::Female => PronounPreferred::SheHer,
                PatientGender::Other => PronounPreferred::TheyThem,
                _ => PronounPreferred::None,
            }
        };
        let (he, him, himself, his, hiss) = match pronoun {
            PronounPreferred::HeHim => ("He", "Him", "Himself", "His", "His"),
            PronounPreferred::SheHer => ("She", "Her", "Herself", "Her", "Hers"),
            PronounPreferred::TheyThem => ("They", "Them", "Themself", "Their", "Theirs"),
            _ => ("The patient", "The patient", "The patient", "The patient's", "The patient's"),
        };

        // Treatment plan procedures.
        let mut tp_procs = String::new();
        let mut tp_procs_prio = String::new();
        let need_procs_pat = has(tags, &["treatmentPlanProcs", "treatmentPlanProcsPriority", "plannedAppointmentInfo", "apptProcs"]);
        let procs_pat: Vec<Procedure> = if need_procs_pat { self.db.select::<Procedure>("WHERE PatNum = ? AND ProcStatus <> ? ORDER BY ProcDate", (pat.pat_num, ProcStat::D.0))? } else { vec![] };
        if has(tags, &["treatmentPlanProcs", "treatmentPlanProcsPriority"]) {
            let prio_defs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::TxPriorities.0,))?;
            let by_tooth = self.db.pref("TreatPlanSortByTooth")?.as_deref() == Some("1");
            let order = |p: &Procedure| if p.priority == 0 { -1 } else { prio_defs.iter().position(|d| d.def_num == p.priority).map_or(-1, |i| i as i32) };
            let mut list: Vec<&Procedure> = procs_pat.iter().filter(|p| matches!(p.proc_status, ProcStat::TP | ProcStat::TPi)).collect();
            list.sort_by(|a, b| {
                (order(a) < 0)
                    .cmp(&(order(b) < 0))
                    .then(order(a).cmp(&order(b)))
                    .then(if by_tooth { crate::chart_entry::tooth_to_int(&a.tooth_num).cmp(&crate::chart_entry::tooth_to_int(&b.tooth_num)) } else { std::cmp::Ordering::Equal })
                    .then(a.proc_date.cmp(&b.proc_date))
                    .then(a.proc_num.cmp(&b.proc_num))
            });
            for p in list.into_iter().filter(|p| p.proc_status == ProcStat::TP) {
                if !tp_procs.is_empty() {
                    tp_procs += "\r\n";
                    tp_procs_prio += "\r\n";
                }
                let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                let descript = format!("{} {}", self.tooth_and_surf(&code, &p.surf, &p.tooth_num, true)?, code.abbr_desc);
                let line = format!("{}, {}, {}", code.proc_code, descript, currency(p.proc_fee));
                let prio = prio_defs.iter().find(|d| d.def_num == p.priority).map(|d| d.item_name.clone()).unwrap_or_default();
                let prio = if prio.is_empty() { "No priority".to_string() } else { prio };
                tp_procs_prio += &format!("{prio}, {line}");
                tp_procs += &line;
            }
        }

        // Referrals.
        let mut referred_from = String::new();
        let mut referred_to = String::new();
        if has(tags, &["referredFrom", "referredTo"]) {
            let attaches = self.db.select::<RefAttach>("WHERE PatNum = ? AND ReferralNum IN (SELECT ReferralNum FROM referral) ORDER BY ItemOrder", (pat.pat_num,))?;
            let spec = |s: &mut Session, n: i64| -> Result<String> { Ok(s.db.select_one::<Def>(n)?.map(|d| d.item_name).unwrap_or_default()) };
            for a in attaches.iter().filter(|a| a.ref_type == ReferralType::RefFrom) {
                if let Some(r) = self.db.select_one::<Referral>(a.referral_num)? {
                    referred_from = if r.is_doctor { format!("{} {} {} : {}", r.f_name, r.l_name, r.title, spec(self, r.specialty)?) } else { format!("{} {}", r.f_name, r.l_name) };
                    break;
                }
            }
            for a in attaches.iter().filter(|a| a.ref_type == ReferralType::RefTo) {
                if let Some(r) = self.db.select_one::<Referral>(a.referral_num)? {
                    referred_to += &if r.is_doctor {
                        format!("{} {} {} : {} {}\r\n", r.f_name, r.l_name, r.title, spec(self, r.specialty)?, short_date_raw(a.ref_date))
                    } else {
                        format!("{} {} {}\r\n", r.f_name, r.l_name, short_date_raw(a.ref_date))
                    };
                }
            }
        }

        // Insurance.
        let ins_tags = [
            "carrierName", "carrier2Name", "carrierAddress", "carrier2Address", "carrierCityStZip", "carrier2CityStZip", "insAnnualMax", "insDeductible", "insDeductibleUsed", "insEmployer",
            "insFeeSchedule", "insFreqBW", "insFreqExams", "insFreqPanoFMX", "insPending", "insPercentages", "insPlanGroupName", "insPlanGroupNumber", "insPlanNote", "insRemaining",
            "insSubBirthDate", "insSubNote", "insType", "insUsed", "ins2AnnualMax", "ins2Deductible", "ins2DeductibleUsed", "ins2Employer", "ins2FreqBW", "ins2FreqExams", "ins2FreqPanoFMX",
            "ins2Pending", "ins2Percentages", "ins2PlanGroupName", "ins2PlanGroupNumber", "ins2Remaining", "ins2Used", "subscriberID", "subscriberNameFL", "subscriber2NameFL",
        ];
        let mut ins1 = Ins::default();
        let mut ins2 = Ins::default();
        let (mut fee_sched, mut plan_note, mut sub_note, mut sub_birth, mut ins_type, mut subscriber_id, mut subscriber_fl, mut subscriber2_fl) =
            (String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new());
        if has(tags, &ins_tags) {
            let data = self.ins_data(pat.pat_num)?;
            let hist_tags = ["insDeductibleUsed", "insPending", "insPercentages", "insRemaining", "insUsed", "ins2DeductibleUsed", "ins2Pending", "ins2Percentages", "ins2Remaining", "ins2Used"];
            let hist = if has(tags, &hist_tags) { self.hist_list(&data, pat.pat_num, today, -1)? } else { vec![] };
            let mut ordinal = crate::claims::dental_ordinal(ClaimKind::Primary, &data);
            if ordinal == 0 {
                ordinal = medical_ordinal(&data);
            }
            let sub_num = ord_sub(&data, ordinal);
            let pat_plan_num = data.pat_plans.iter().find(|p| p.ins_sub_num == sub_num).map_or(0, |p| p.pat_plan_num);
            let sub = self.sub_or_db(&data, sub_num)?;
            let subscriber = if sub.subscriber == pat.pat_num {
                Some(pat.clone())
            } else if guar_row.as_ref().is_some_and(|g| g.pat_num == sub.subscriber) {
                guar_row.clone()
            } else {
                self.db.select_one::<Patient>(sub.subscriber)?
            };
            if let Some(s) = &subscriber {
                sub_birth = short_date_raw(s.birthdate);
            }
            sub_note = sub.subsc_note.clone();
            if let Some(plan) = self.plan_or_db(&data, sub.plan_num)? {
                fee_sched = self.db.select_one::<FeeSched>(plan.fee_sched)?.map(|f| f.description).unwrap_or_default();
                plan_note = plan.plan_note.clone();
                subscriber_id = sub.subscriber_id.clone();
                if let Some(s) = &subscriber {
                    subscriber_fl = name_fl(&s.l_name, &s.f_name, &s.preferred, &s.middle_i);
                }
                ins_type = match plan.plan_type.as_str() {
                    "p" => "PPO Percentage",
                    "f" => "Medicaid or Flat Copay",
                    "c" => "Capitation",
                    "" => "Category Percentage",
                    _ => "",
                }
                .to_string();
                ins1 = self.ins_block(&data, &hist, &plan, pat_plan_num, sub_num, pat.pat_num, today)?;
            }
            let sub2_num = ord_sub(&data, crate::claims::dental_ordinal(ClaimKind::Secondary, &data));
            let pat_plan2 = data.pat_plans.iter().find(|p| p.ins_sub_num == sub2_num).map_or(0, |p| p.pat_plan_num);
            let sub2 = self.sub_or_db(&data, sub2_num)?;
            if let Some(plan) = self.plan_or_db(&data, sub2.plan_num)? {
                if let Some(s) = self.db.select_one::<Patient>(sub2.subscriber)? {
                    subscriber2_fl = name_fl(&s.l_name, &s.f_name, &s.preferred, &s.middle_i);
                }
                ins2 = self.ins_block(&data, &hist, &plan, pat_plan2, sub2_num, pat.pat_num, today)?;
            }
        }

        // Treatment plan.
        let (mut date_tp, mut tp_addr, mut tp_csz, mut tp_name) = (String::new(), String::new(), String::new(), String::new());
        if has(tags, &["dateOfLastSavedTP", "tpResponsPartyAddress", "tpResponsPartyCityStZip", "tpResponsPartyNameFL"]) {
            let plans = self.db.select::<TreatPlan>("WHERE PatNum = ? AND TPStatus = 0 ORDER BY DateTP", (pat.pat_num,))?;
            if let Some(tp) = plans.last() {
                date_tp = short_date_raw(tp.date_tp);
                if let Some(r) = self.db.select_one::<Patient>(tp.respons_party)? {
                    tp_addr = if r.address2.is_empty() { r.address.clone() } else { format!("{}, {}", r.address, r.address2) };
                    tp_csz = format!("{}, {}  {}", r.city, r.state, r.zip);
                    tp_name = name_fl(&r.l_name, &r.f_name, &r.preferred, &r.middle_i);
                }
            }
        }

        // Procedure log dates.
        let mut last = [String::new(), String::new(), String::new(), String::new(), String::new(), String::new()];
        if has(tags, &["dateLastBW", "dateLastExam", "dateLastPerio", "dateLastPanoFMX", "dateLastProphy", "dateLastSrp"]) {
            let groups = self.db.select::<CodeGroup>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
            let data = self.ins_data(pat.pat_num)?;
            let fixed = |f: EnumCodeGroupFixed| groups.iter().find(|g| g.code_group_fixed == f).map_or(vec![], |g| data.code_nums_for_proc_codes(&g.proc_codes));
            let lists = [fixed(EnumCodeGroupFixed::BW), fixed(EnumCodeGroupFixed::Exam), fixed(EnumCodeGroupFixed::Perio), fixed(EnumCodeGroupFixed::PanoFMX), fixed(EnumCodeGroupFixed::Prophy), fixed(EnumCodeGroupFixed::SRP)];
            let mut all: Vec<i64> = vec![];
            for i in [3, 0, 1, 2, 4, 5] {
                all.extend(&lists[i]);
            }
            if !all.is_empty() {
                let nums: Vec<String> = all.iter().map(|n| n.to_string()).collect();
                let procs = self.db.select::<Procedure>(&format!("WHERE PatNum = ? AND CodeNum IN ({}) AND ProcStatus <> ? ORDER BY ProcDate", nums.join(",")), (pat.pat_num, ProcStat::D.0))?;
                let mut newest = [NaiveDate::MIN; 6];
                for p in procs.iter().filter(|p| matches!(p.proc_status, ProcStat::C | ProcStat::EC | ProcStat::EO)) {
                    for k in 0..6 {
                        if lists[k].contains(&p.code_num) && p.proc_date > newest[k] {
                            newest[k] = p.proc_date;
                            last[k] = short_date_raw(p.proc_date);
                        }
                    }
                }
            }
        }

        // Recalls.
        let (mut due_bw, mut due_pano, mut recall_due, mut recall_interval, mut recall_sched, mut fam_recall) =
            (yes_no(false), yes_no(false), String::new(), String::new(), yes_no(false), String::new());
        if has(tags, &["dueForBWYN", "dueForPanoYN", "dateRecallDue", "recallInterval", "recallScheduledYN", "famRecallDue"]) {
            let nums: Vec<String> = family.iter().map(|p| p.pat_num.to_string()).collect();
            let recalls = if nums.is_empty() { vec![] } else { self.db.select::<Recall>(&format!("WHERE PatNum IN ({})", nums.join(",")), ())? };
            let prophy: i64 = self.db.pref("RecallTypeSpecialProphy")?.and_then(|v| v.parse().ok()).unwrap_or(0);
            let perio: i64 = self.db.pref("RecallTypeSpecialPerio")?.and_then(|v| v.parse().ok()).unwrap_or(0);
            let types = self.db.select::<RecallType>("", ())?;
            for r in recalls.iter().filter(|r| r.pat_num == pat.pat_num) {
                if r.date_due > today || r.date_due.year() < 1880 || r.is_disabled || r.disable_until_date > today {
                    continue;
                }
                if r.disable_until_balance > 0.0 && r.disable_until_balance < fam0.bal_total - fam0.ins_est {
                    continue;
                }
                let procs: Vec<String> = types.iter().find(|t| t.recall_type_num == r.recall_type_num).map_or(vec![], |t| if t.procedures.is_empty() { vec![] } else { t.procedures.split(',').map(String::from).collect() });
                for c in &procs {
                    if ["D0210", "D0270", "D0272", "D0274", "D0277", "D0273"].contains(&c.as_str()) {
                        due_bw = yes_no(true);
                    }
                    if ["D0210", "D0330"].contains(&c.as_str()) {
                        due_pano = yes_no(true);
                    }
                }
            }
            let pp = |n: i64, exclude_sched: bool| recalls.iter().find(|r| r.pat_num == n && (r.recall_type_num == prophy || r.recall_type_num == perio) && (!exclude_sched || r.date_scheduled.year() < 1880));
            if let Some(r) = pp(pat.pat_num, false).filter(|r| !r.is_disabled) {
                if r.date_due.year() > 1880 {
                    recall_due = short_date_raw(r.date_due);
                }
                recall_interval = interval(r.recall_interval);
                if r.date_scheduled >= today {
                    recall_sched = yes_no(true);
                }
            }
            for m in &family {
                let Some(r) = pp(m.pat_num, true) else { continue };
                if r.is_disabled || r.date_due == NaiveDate::MIN || r.date_due.year() <= 1 || r.date_due >= today {
                    continue;
                }
                if !fam_recall.is_empty() {
                    fam_recall += "\r\n";
                }
                let desc = types.iter().find(|t| t.recall_type_num == r.recall_type_num).map(|t| t.description.clone()).unwrap_or_default();
                fam_recall += &format!("{}, {} {}", m.f_name, short_date_raw(r.date_due), desc);
            }
        }

        // Appointments.
        let (mut dt_last, mut d_last, mut next_t, mut next_d, mut all_future, mut fam_future, mut planned, mut month_spelled, mut appt_procs, mut appt_prov) =
            (String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new());
        let dt = |t: NaiveDateTime| format!("{}  {}", short_date_raw(t.date()), short_time(t));
        let dt1 = |t: NaiveDateTime| format!("{} {}", short_date_raw(t.date()), short_time(t));
        let appt_tags = ["dateTimeLastAppt", "dateLastAppt", "nextSchedApptDateT", "nextSchedApptDate", "plannedAppointmentInfo", "apptDateMonthSpelled", "apptProcs", "apptProvNameFormal"];
        let appts = if has(tags, &appt_tags) {
            self.db.select::<Appointment>("WHERE PatNum = ? AND NOT (AptDateTime < '1880-01-01' AND AptStatus = ?) ORDER BY AptDateTime", (pat.pat_num, ApptStatus::UnschedList.0))?
        } else {
            vec![]
        };
        for a in appts.iter().filter(|a| matches!(a.apt_status, ApptStatus::Scheduled | ApptStatus::Complete | ApptStatus::None)) {
            if a.apt_date_time < now {
                dt_last = dt(a.apt_date_time);
                d_last = short_date_raw(a.apt_date_time.date());
            } else if next_t.is_empty() {
                next_t = dt(a.apt_date_time);
                next_d = short_date_raw(a.apt_date_time.date());
                break;
            }
        }
        if has(tags, &["apptsAllFuture", "nextSchedApptsFam"]) {
            let nums: Vec<String> = family.iter().map(|p| p.pat_num.to_string()).collect();
            let future = if nums.is_empty() {
                vec![]
            } else {
                self.db.select::<Appointment>(&format!("WHERE PatNum IN ({}) AND AptDateTime > NOW() AND AptStatus = ? ORDER BY AptDateTime", nums.join(",")), (ApptStatus::Scheduled.0,))?
            };
            for a in future.iter().filter(|a| a.pat_num == pat.pat_num) {
                all_future += &format!("{} : {}\r\n", dt1(a.apt_date_time), a.proc_descript);
            }
            for m in &family {
                if let Some(a) = future.iter().find(|a| a.pat_num == m.pat_num) {
                    fam_future += &format!("{}: {} : {}\r\n", m.f_name, dt1(a.apt_date_time), a.proc_descript);
                }
            }
        }
        if has(tags, &["plannedAppointmentInfo"]) {
            let p = self.db.select::<Appointment>(
                "WHERE AptNum = (SELECT a.AptNum FROM appointment a LEFT JOIN appointment n ON a.AptNum = n.NextAptNum WHERE a.AptStatus = ? AND a.PatNum = ? AND (n.AptStatus IS NULL OR n.AptStatus <> ?) ORDER BY a.ItemOrderPlanned LIMIT 1)",
                (ApptStatus::Planned.0, pat.pat_num, ApptStatus::Complete.0),
            )?;
            if let Some(p) = p.first() {
                for a in appts.iter().filter(|a| a.apt_num == p.apt_num) {
                    planned = format!("Procedures: {}\r\n", a.proc_descript);
                    let total = a.pattern.chars().count() as i32 * 5;
                    let (h, m) = (total / 60, total % 60);
                    planned += "Appt Length: ";
                    if h > 0 {
                        planned += &format!("{h} hours, ");
                    }
                    planned += &format!("{m} min\r\n");
                }
            }
        }
        if apt_num > 0 {
            if let Some(a) = appts.iter().find(|a| a.apt_num == apt_num) {
                if a.apt_date_time.year() > 1880 {
                    month_spelled = a.apt_date_time.format("%B %d, %Y").to_string();
                }
                let mut v = vec![];
                for p in procs_pat.iter().filter(|p| p.apt_num == a.apt_num) {
                    let code = self.db.select_one::<ProcedureCode>(p.code_num)?.unwrap_or_default();
                    let mut s = if code.layman_term.is_empty() { code.descript.clone() } else { code.layman_term.clone() };
                    let ts = self.tooth_and_surf(&code, &p.surf, &p.tooth_num, true)?;
                    let ts = ts.trim_end_matches('-');
                    if !ts.trim().is_empty() {
                        s += &format!(" {ts}");
                    }
                    v.push(s);
                }
                appt_procs = v.join("\r\n");
                appt_prov = self.formal_name_mi(a.prov_num)?;
            }
        }

        // Clinics.
        let clinic_tags = ["clinicDescription", "clinicAddress", "clinicCityStZip", "clinicPhone", "clinicPatDescription", "clinicPatAddress", "clinicPatCityStZip", "clinicPatPhone"];
        let (mut c_desc, mut c_addr, mut c_csz, mut c_phone) = (String::new(), String::new(), String::new(), String::new());
        if has(tags, &clinic_tags) {
            (c_desc, c_addr, c_csz, c_phone) = self.clinic_texts(pat.clinic_num)?;
        }
        let (mut cc_desc, mut cc_addr, mut cc_csz, mut cc_phone) = (String::new(), String::new(), String::new(), String::new());
        if has(tags, &["clinicCurDescription", "clinicCurAddress", "clinicCurCityStZip", "clinicCurPhone"]) {
            // Clinics.ClinicNum: the clinic this computer works in (0 while clinics are off).
            (cc_desc, cc_addr, cc_csz, cc_phone) = self.clinic_texts(crate::clinics::current())?;
        }

        // Problems, allergies, medications.
        let mut problems = String::new();
        if has(tags, &["activeProblems"]) {
            for d in self.db.select::<Disease>("WHERE PatNum = ? AND ProbStatus = ?", (pat.pat_num, ProblemStatus::Active.0))? {
                if !problems.is_empty() {
                    problems += ", ";
                }
                problems += &self.db.select_one::<DiseaseDef>(d.disease_def_num)?.map(|x| x.disease_name).unwrap_or_default();
            }
        }
        let mut allergies = String::new();
        if has(tags, &["activeAllergies"]) {
            for a in self.db.select::<Allergy>("WHERE PatNum = ? AND StatusIsActive <> 0", (pat.pat_num,))? {
                // The separator comes first, so an allergy whose definition is gone leaves an empty entry, as in 24.3.
                if !allergies.is_empty() {
                    allergies += ", ";
                }
                allergies += &self.db.select_one::<AllergyDef>(a.allergy_def_num)?.map(|d| d.description).unwrap_or_default();
            }
        }
        let mut meds = String::new();
        if has(tags, &["currentMedications"]) {
            for m in self.db.select::<MedicationPat>("WHERE PatNum = ? AND (DateStop < '1880-01-01' OR DateStop >= CURDATE())", (pat.pat_num,))? {
                let mut d = m.med_descript.clone();
                if let Some(med) = self.db.select_one::<Medication>(m.medication_num)? {
                    d = med.med_name.clone();
                    if med.medication_num != med.generic_num {
                        if let Some(g) = self.db.select_one::<Medication>(med.generic_num)? {
                            d += &format!(" ({})", g.med_name);
                        }
                    }
                }
                meds += &format!("{}{d}", if meds.is_empty() { "" } else { ", " });
            }
        }
        let mut popups = String::new();
        if has(tags, &["famPopups"]) {
            let mut sql = "WHERE (PatNum IN (SELECT PatNum FROM patient WHERE Guarantor = ?) ".to_string();
            if pat.super_family != 0 {
                sql += &format!("OR PatNum IN (SELECT PatNum FROM patient WHERE SuperFamily = {}) ", pat.super_family);
            }
            sql += ") AND IsArchived = 0 ORDER BY PopupLevel DESC, PatNum";
            for p in self.db.select::<Popup>(&sql, (pat.guarantor,))? {
                if p.date_time_disabled.year() > 1 && p.date_time_disabled < now {
                    continue;
                }
                if !popups.is_empty() {
                    popups += ", ";
                }
                popups += &p.description;
            }
        }
        let pri_prov = if has(tags, &["priProvNameFormal"]) {
            let p = if pat.pri_prov != 0 { pat.pri_prov } else { self.db.pref("PracticeDefaultProv")?.and_then(|v| v.parse().ok()).unwrap_or(0) };
            self.formal_name_mi(p)?
        } else {
            String::new()
        };

        let g = guar_row.clone().unwrap_or_default();
        let mut out = vec![];
        for t in tags {
            let v = match t.as_str() {
                "dateToday" => short_date_raw(today),
                "dateTodayLong" => today.format("%A, %B %-d, %Y").to_string(),
                "practiceTitle" => self.db.pref("PracticeTitle")?.unwrap_or_default(),
                "activeAllergies" => allergies.clone(),
                "activeProblems" => problems.clone(),
                "address" => if pat.address2.is_empty() { pat.address.clone() } else { format!("{}, {}", pat.address, pat.address2) },
                "apptsAllFuture" => all_future.trim_end().to_string(),
                "apptDateMonthSpelled" => month_spelled.clone(),
                "apptModNote" => pat.appt_mod_note.clone(),
                "apptProcs" => appt_procs.clone(),
                "apptProvNameFormal" => appt_prov.clone(),
                "age" => {
                    let a = super::age_years(pat.birthdate, today);
                    if a == 0 { String::new() } else { a.to_string() }
                }
                "balTotal" => currency(fam0.bal_total),
                "bal_0_30" => currency(fam0.bal_0_30),
                "bal_31_60" => currency(fam0.bal_31_60),
                "bal_61_90" => currency(fam0.bal_61_90),
                "balOver90" => currency(fam0.bal_over90),
                "balInsEst" => currency(fam0.ins_est),
                "balTotalMinusInsEst" => currency(fam0.bal_total - fam0.ins_est),
                "BillingType" => self.db.select_one::<Def>(pat.billing_type)?.map(|d| d.item_name).unwrap_or_default(),
                "Birthdate" => short_date(pat.birthdate),
                "carrierName" => ins1.carrier_name.clone(),
                "carrier2Name" => ins2.carrier_name.clone(),
                "ChartNumber" => pat.chart_number.clone(),
                "carrierAddress" => ins1.carrier_address.clone(),
                "carrier2Address" => ins2.carrier_address.clone(),
                "carrierCityStZip" => ins1.carrier_csz.clone(),
                "carrier2CityStZip" => ins2.carrier_csz.clone(),
                "cityStateZip" => format!("{}, {}  {}", pat.city, pat.state, pat.zip),
                "clinicDescription" | "clinicPatDescription" => c_desc.clone(),
                "clinicAddress" | "clinicPatAddress" => c_addr.clone(),
                "clinicCityStZip" | "clinicPatCityStZip" => c_csz.clone(),
                "clinicPhone" | "clinicPatPhone" => c_phone.clone(),
                "clinicCurDescription" => cc_desc.clone(),
                "clinicCurAddress" => cc_addr.clone(),
                "clinicCurCityStZip" => cc_csz.clone(),
                "clinicCurPhone" => cc_phone.clone(),
                "currentMedications" => meds.clone(),
                "DateFirstVisit" => short_date(pat.date_first_visit),
                "dateLastAppt" => d_last.clone(),
                "dateLastBW" => last[0].clone(),
                "dateLastExam" => last[1].clone(),
                "dateLastPerio" => last[2].clone(),
                "dateLastPanoFMX" => last[3].clone(),
                "dateLastProphy" => last[4].clone(),
                "dateLastSrp" => last[5].clone(),
                "dateOfLastSavedTP" => date_tp.clone(),
                "dateRecallDue" => recall_due.clone(),
                "dateTimeLastAppt" => dt_last.clone(),
                "dueForBWYN" => due_bw.clone(),
                "dueForPanoYN" => due_pano.clone(),
                "Email" => pat.email.clone(),
                "famFinNote" => note.fam_financial.clone(),
                "famFinUrgNote" => fam0.fam_fin_urg_note.clone(),
                "famRecallDue" => fam_recall.clone(),
                "guarantorHmPhone" => g.hm_phone.clone(),
                "guarantorNameF" => g.f_name.clone(),
                "guarantorNameFL" => if guar_row.is_some() { name_fl(&g.l_name, &g.f_name, &g.preferred, &g.middle_i) } else { String::new() },
                "guarantorNameL" => g.l_name.clone(),
                "guarantorNamePref" => g.preferred.clone(),
                "guarantorNameLF" => if guar_row.is_some() { name_lf(&g.l_name, &g.f_name, &g.preferred, &g.middle_i) } else { String::new() },
                "guarantorWirelessPhone" => g.wireless_phone.clone(),
                "guarantorWkPhone" => g.wk_phone.clone(),
                "gender" => pat.gender.name().to_string(),
                "genderHeShe" => he.to_string(),
                "genderheshe" => he.to_lowercase(),
                "genderHimHer" => him.to_string(),
                "genderhimher" => him.to_lowercase(),
                "genderHimselfHerself" => himself.to_string(),
                "genderhimselfherself" => himself.to_lowercase(),
                "genderHisHer" => his.to_string(),
                "genderhisher" => his.to_lowercase(),
                "genderHisHers" => hiss.to_string(),
                "genderhishers" => hiss.to_lowercase(),
                "HmPhone" => pat.hm_phone.clone(),
                "insAnnualMax" => ins1.annual_max.clone(),
                "insDeductible" => ins1.deductible.clone(),
                "insDeductibleUsed" => ins1.deductible_used.clone(),
                "insEmployer" => ins1.employer.clone(),
                "insFeeSchedule" => fee_sched.clone(),
                "insFreqBW" => ins1.freq_bw.trim_end().to_string(),
                "insFreqExams" => ins1.freq_exams.trim_end().to_string(),
                "insFreqPanoFMX" => ins1.freq_pano.trim_end().to_string(),
                "insPending" => ins1.pending.clone(),
                "insPercentages" => ins1.percentages.clone(),
                "insPlanGroupNumber" => ins1.group_num.clone(),
                "insPlanGroupName" => ins1.group_name.clone(),
                "insPlanNote" => plan_note.clone(),
                "insType" => ins_type.clone(),
                "insSubBirthDate" => sub_birth.clone(),
                "insSubNote" => sub_note.clone(),
                "insRemaining" => ins1.remaining.clone(),
                "insUsed" => ins1.used.clone(),
                "ins2AnnualMax" => ins2.annual_max.clone(),
                "ins2Deductible" => ins2.deductible.clone(),
                "ins2DeductibleUsed" => ins2.deductible_used.clone(),
                "ins2Employer" => ins2.employer.clone(),
                "ins2FreqBW" => ins2.freq_bw.trim_end().to_string(),
                "ins2FreqExams" => ins2.freq_exams.trim_end().to_string(),
                "ins2FreqPanoFMX" => ins2.freq_pano.trim_end().to_string(),
                "ins2PlanGroupNumber" => ins2.group_num.clone(),
                "ins2PlanGroupName" => ins2.group_name.clone(),
                "ins2Pending" => ins2.pending.clone(),
                "ins2Percentages" => ins2.percentages.clone(),
                "ins2Remaining" => ins2.remaining.clone(),
                "ins2Used" => ins2.used.clone(),
                "medicalSummary" => note.medical.clone(),
                "MedUrgNote" => pat.med_urg_note.clone(),
                "nameF" => pat.f_name.clone(),
                "nameFL" => name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
                "nameFLFormal" => super::name_fl_formal(pat),
                "nameL" => pat.l_name.clone(),
                "nameLF" => name_lf(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
                "nameMI" => pat.middle_i.clone(),
                "namePref" => pat.preferred.clone(),
                "namePreferredOrFirst" => if pat.preferred.trim().is_empty() { pat.f_name.clone() } else { pat.preferred.clone() },
                "nextSchedApptDate" => next_d.clone(),
                "nextSchedApptDateT" => next_t.clone(),
                "nextSchedApptsFam" => fam_future.trim_end().to_string(),
                "PatNum" => pat.pat_num.to_string(),
                "famPopups" => popups.clone(),
                "plannedAppointmentInfo" => planned.clone(),
                "premedicateYN" => yes_no(pat.premed),
                "priProvNameFormal" => pri_prov.clone(),
                "recallInterval" => recall_interval.clone(),
                "recallScheduledYN" => recall_sched.clone(),
                "referredFrom" => referred_from.clone(),
                "referredTo" => referred_to.trim_end().to_string(),
                "salutation" => super::salutation(pat),
                "serviceNote" => note.service.clone(),
                "siteDescription" => self.db.select_one::<Site>(pat.site_num)?.map(|s| s.description).unwrap_or_default(),
                "SSN" => pat.ssn.clone(),
                "subscriberID" => subscriber_id.clone(),
                "subscriberNameFL" => subscriber_fl.clone(),
                "subscriber2NameFL" => subscriber2_fl.clone(),
                "timeNow" => short_time(now),
                "tpResponsPartyAddress" => tp_addr.clone(),
                "tpResponsPartyCityStZip" => tp_csz.clone(),
                "tpResponsPartyNameFL" => tp_name.clone(),
                "treatmentNote" => note.treatment.clone(),
                "treatmentPlanProcs" => tp_procs.clone(),
                "treatmentPlanProcsPriority" => tp_procs_prio.clone(),
                "WirelessPhone" => pat.wireless_phone.clone(),
                "WkPhone" => pat.wk_phone.clone(),
                _ => continue,
            };
            out.push((format!("[{t}]"), v));
        }
        Ok(out)
    }

    /// The clinic's description, address, city/state/zip and phone, or the practice's when there is no clinic.
    fn clinic_texts(&mut self, clinic_num: i64) -> Result<(String, String, String, String)> {
        let clinic = if clinic_num == 0 { None } else { self.db.select_one::<Clinic>(clinic_num)? };
        let (d, a, csz, phone) = match clinic {
            Some(c) => (c.description.clone(), if c.address2.is_empty() { c.address.clone() } else { format!("{}, {}", c.address, c.address2) }, format!("{}, {}  {}", c.city, c.state, c.zip), c.phone.clone()),
            None => {
                let p = |s: &mut Session, n: &str| -> Result<String> { Ok(s.db.pref(n)?.unwrap_or_default()) };
                let mut a = p(self, "PracticeAddress")?;
                let a2 = p(self, "PracticeAddress2")?;
                if !a2.is_empty() {
                    a += &format!(", {a2}");
                }
                (p(self, "PracticeTitle")?, a, format!("{}, {}  {}", p(self, "PracticeCity")?, p(self, "PracticeST")?, p(self, "PracticeZip")?), p(self, "PracticePhone")?)
            }
        };
        Ok((d, a, csz, crate::setup_provs::phone_reformat(&phone)))
    }
}
