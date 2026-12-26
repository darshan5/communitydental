//! Treatment Finder (FormRpTreatmentFinder with RpTreatmentFinder.GetTreatmentFinderList): patients with treatment
//! planned work, their insurance maximums, amounts used and pending, and what remains.
use crate::format::short_date_raw;
use crate::report_daily::{cell_f64, cell_text, n2, text_rows};
use crate::{Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate};
use std::collections::HashMap;

/// The window.
#[derive(Clone, Debug)]
pub struct TreatFinderOpts {
    pub include_no_ins: bool,
    pub include_with_appts: bool,
    /// 0 calendar year, 1-12 the renewal month.
    pub month_start: u32,
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
    pub over_amount: String,
    pub provs: Vec<(i64, String)>,
    pub prov_all: bool,
    pub prov_sel: Vec<usize>,
    pub bills: Vec<Def>,
    pub bill_all: bool,
    pub bill_sel: Vec<usize>,
    pub code_from: String,
    pub code_to: String,
    pub assume_general: bool,
    pub treating_prov: bool,
    /// comboClinics (All with hidden, Unassigned, multi-select), shown with clinics on.
    pub clinics: crate::clinics_reports::ClinicCombo,
}

/// One row: the patient, the grid's cells and the export's raw values.
#[derive(Clone, Debug, Default)]
pub struct TreatFinderRow {
    pub pat_num: i64,
    /// LName, FName, Contact, Annual Max, Amt Used, Amt Pend, Amt Rem, Treat Plan, Insurance Carrier.
    pub cells: Vec<String>,
    /// The data table's columns, for the export and labels.
    pub raw: Vec<String>,
}

/// BenefitLogic.ComputeRenewDate.
fn renew_date(today: NaiveDate, month: u32) -> NaiveDate {
    if month == 0 {
        return NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap();
    }
    if month <= today.month() {
        return NaiveDate::from_ymd_opt(today.year(), month, 1).unwrap();
    }
    NaiveDate::from_ymd_opt(today.year() - 1, month, 1).unwrap()
}

impl Session {
    /// FormRpTreatmentFinder_Load.
    pub fn treat_finder_open(&mut self) -> Result<TreatFinderOpts> {
        let provs = self.daily_providers()?;
        let mut pl = vec![];
        for p in &provs {
            pl.push((p.prov_num, self.daily_prov_long_desc(p)?));
        }
        let bills = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?;
        let today = self.today();
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicCombo::load(&mut self.db, &user, true, true, true, "Unassigned")?;
        Ok(TreatFinderOpts {
            include_no_ins: false,
            include_with_appts: false,
            month_start: 0,
            date_from: today.checked_sub_months(chrono::Months::new(12)),
            date_to: Some(today),
            over_amount: String::new(),
            provs: pl,
            prov_all: true,
            prov_sel: vec![],
            bills,
            bill_all: true,
            bill_sel: vec![],
            code_from: String::new(),
            code_to: String::new(),
            assume_general: self.db.pref("TreatFinderProcsAllGeneral")?.as_deref() == Some("1"),
            treating_prov: false,
            clinics,
        })
    }

    /// FillGrid with GetTreatmentFinderList; with clinics on the patients' clinic is filtered on and shown last.
    pub fn treat_finder_run(&mut self, o: &TreatFinderOpts) -> Result<Vec<TreatFinderRow>> {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('\'', "\\'");
        let above: f64 = o.over_amount.trim().parse().unwrap_or(0.0);
        let provs: Vec<i64> = if o.prov_all { vec![0] } else { o.prov_sel.iter().map(|i| o.provs[*i].0).collect() };
        let bills: Vec<i64> = if o.bill_all { vec![0] } else { o.bill_sel.iter().map(|i| o.bills[*i].def_num).collect() };
        let join = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        // GetDictAmtPlanned.
        let mut q = "SELECT procedurelog.PatNum,SUM(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)) AmtPlanned FROM procedurelog \
            INNER JOIN patient ON patient.PatNum=procedurelog.PatNum"
            .to_string();
        if !o.code_from.is_empty() {
            q += " INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum";
        }
        q += " WHERE procedurelog.ProcStatus=1 AND patient.PatStatus=0";
        if !o.code_from.is_empty() {
            q += &format!(" AND procedurecode.ProcCode>='{}' AND procedurecode.ProcCode<='{}'", esc(&o.code_from), esc(&o.code_to));
        }
        let from = o.date_from.filter(|d| d.year() > 1880);
        let to = o.date_to.filter(|d| d.year() > 1880);
        if let Some(f) = from {
            q += &format!(" AND procedurelog.DateTP>={}", f.format("'%Y-%m-%d 00:00:00'"));
        }
        if let Some(t) = to {
            if from.is_none_or(|f| f <= t) {
                q += &format!(" AND procedurelog.DateTP<={}", t.format("'%Y-%m-%d 00:00:00'"));
            }
        }
        if !provs.is_empty() && !provs.contains(&0) {
            q += &format!(" AND {} IN ({})", if o.treating_prov { "procedurelog.ProvNum" } else { "patient.PriProv" }, join(&provs));
        }
        if !bills.is_empty() && !bills.contains(&0) {
            q += &format!(" AND patient.BillingType IN ({})", join(&bills));
        }
        let user = self.user.clone();
        let clinic_nums = o.clinics.nums(&mut self.db, &user)?;
        if o.clinics.enabled && !clinic_nums.is_empty() {
            q += &format!(" AND patient.ClinicNum IN ({})", join(&clinic_nums));
        }
        if !o.include_with_appts {
            q += " AND procedurelog.PatNum NOT IN ( SELECT PatNum FROM appointment WHERE appointment.AptStatus=1 AND appointment.AptDateTime>=CURDATE())";
        }
        q += " GROUP BY procedurelog.PatNum HAVING AmtPlanned>0 ORDER BY NULL";
        let planned_rows = text_rows(&mut self.db, &q)?;
        if planned_rows.is_empty() {
            return Ok(vec![]);
        }
        let planned: HashMap<i64, f64> = planned_rows.iter().map(|r| (cell_f64(&r[0]) as i64, cell_f64(&r[1]))).collect();
        let pats = planned_rows.iter().map(|r| cell_text(&r[0])).collect::<Vec<_>>().join(",");
        let renew = renew_date(chrono::Local::now().date_naive(), o.month_start);
        let renew_end = renew.checked_add_months(chrono::Months::new(12)).unwrap() - chrono::Duration::days(1);
        let select_cov = "SUM(CASE WHEN claimproc.Status=0 AND claimproc.InsPayAmt=0 THEN claimproc.InsPayEst ELSE 0 END) AmtPending, \
            SUM(CASE WHEN claimproc.Status IN (1,3,4) THEN claimproc.InsPayAmt ELSE 0 END) AmtUsed FROM claimproc";
        let mut where_cov = String::new();
        if !o.assume_general {
            where_cov += "LEFT JOIN procedurelog pl ON pl.ProcNum=claimproc.ProcNum LEFT JOIN procedurecode pc ON pc.CodeNum=pl.CodeNum LEFT JOIN ( \
                SELECT inssub.InsSubNum,COALESCE(cp.FromCode,pc.ProcCode) AS FromCode,COALESCE(cp.ToCode,pc.ProcCode) AS ToCode FROM inssub \
                INNER JOIN benefit b ON b.PlanNum=inssub.PlanNum LEFT JOIN covcat cc ON cc.CovCatNum=b.CovCatNum LEFT JOIN covspan cp ON cp.CovCatNum=cc.CovCatNum \
                LEFT JOIN procedurecode pc ON pc.CodeNum=b.CodeNum WHERE b.BenefitType=5 AND b.QuantityQualifier=0 AND b.TimePeriod IN (1,2) \
                AND (cc.CovCatNum IS NOT NULL OR b.CodeNum!=0) ) procCheck ON procCheck.InsSubNum=claimproc.InsSubNum AND pc.ProcCode BETWEEN procCheck.FromCode AND procCheck.ToCode ";
        }
        where_cov += &format!(
            "WHERE claimproc.Status IN (0,1,3,4) AND claimproc.ProcDate BETWEEN {} AND {} AND claimproc.PatNum IN ({pats})",
            renew.format("'%Y-%m-%d'"),
            renew_end.format("'%Y-%m-%d'")
        );
        if !o.assume_general {
            where_cov += " AND procCheck.InsSubNum IS NULL";
        }
        let q = format!(
            "SELECT patplan.PatPlanNum, {select_cov} INNER JOIN patplan ON patplan.PatNum=claimproc.PatNum AND patplan.InsSubNum=claimproc.InsSubNum {where_cov} \
            GROUP BY patplan.PatPlanNum ORDER BY NULL"
        );
        let pat_info: HashMap<i64, (f64, f64)> = text_rows(&mut self.db, &q)?.iter().map(|r| (cell_f64(&r[0]) as i64, (cell_f64(&r[1]), cell_f64(&r[2])))).collect();
        let q = format!("SELECT claimproc.InsSubNum, {select_cov} {where_cov} GROUP BY claimproc.InsSubNum ORDER BY NULL");
        let fam_info: HashMap<i64, (f64, f64)> = text_rows(&mut self.db, &q)?.iter().map(|r| (cell_f64(&r[0]) as i64, (cell_f64(&r[1]), cell_f64(&r[2])))).collect();
        let q = format!(
            "SELECT benefit.PlanNum, MAX(CASE WHEN CoverageLevel!=2 THEN MonetaryAmt ELSE -1 END) AnnualMaxInd, MAX(CASE WHEN CoverageLevel=2 THEN MonetaryAmt ELSE -1 END) AnnualMaxFam \
            FROM benefit INNER JOIN inssub ON inssub.PlanNum=benefit.PlanNum INNER JOIN patplan ON patplan.InsSubNum=inssub.InsSubNum LEFT JOIN covcat ON benefit.CovCatNum=covcat.CovCatNum \
            WHERE COALESCE(covcat.EbenefitCat,1)=1 AND benefit.BenefitType=5 AND benefit.MonetaryAmt>0 AND benefit.QuantityQualifier=0 AND patplan.PatNum IN ({pats}) \
            GROUP BY benefit.PlanNum ORDER BY NULL"
        );
        let maxes: HashMap<i64, (f64, f64)> = text_rows(&mut self.db, &q)?.iter().map(|r| (cell_f64(&r[0]) as i64, (cell_f64(&r[1]), cell_f64(&r[2])))).collect();
        let mut q = format!(
            "SELECT patient.PatNum,patient.LName,patient.FName,patient.Email,patient.HmPhone,patient.WirelessPhone,patient.WkPhone,patient.PreferRecallMethod,patient.Address,\
            patient.Address2,patient.City,patient.State,patient.Zip,patient.PriProv,patient.BillingType,patplan.PatPlanNum,inssub.InsSubNum,inssub.PlanNum,\
            COALESCE(carrier.CarrierName,'') carrierName,COALESCE(clinic.Abbr,'Unassigned') clinicAbbr FROM patient LEFT JOIN patplan ON patient.PatNum=patplan.PatNum \
            LEFT JOIN inssub ON patplan.InsSubNum=inssub.InsSubNum LEFT JOIN insplan ON insplan.PlanNum=inssub.PlanNum LEFT JOIN carrier ON insplan.CarrierNum=carrier.CarrierNum \
            LEFT JOIN clinic ON clinic.ClinicNum=patient.ClinicNum WHERE patient.PatStatus=0 AND patient.PatNum IN ({pats})"
        );
        if !o.include_no_ins {
            q += &format!(" AND patplan.Ordinal=1 AND insplan.MonthRenew={}", o.month_start);
        }
        let raw = text_rows(&mut self.db, &q)?;
        let email_pref = self.db.pref("RecallUseEmailIfHasEmailAddress")?.as_deref() == Some("1");
        let mut out = vec![];
        for r in &raw {
            let t = |i: usize| cell_text(&r[i]);
            let pat_num = cell_f64(&r[0]) as i64;
            let (pp, sub, plan) = (cell_f64(&r[15]) as i64, cell_f64(&r[16]) as i64, cell_f64(&r[17]) as i64);
            let amt_planned = planned.get(&pat_num).copied().unwrap_or(0.0);
            let (pat_pend, pat_used) = pat_info.get(&pp).copied().unwrap_or((0.0, 0.0));
            let (fam_pend, fam_used) = fam_info.get(&sub).copied().unwrap_or((0.0, 0.0));
            let (pat_max, fam_max) = maxes.get(&plan).copied().unwrap_or((0.0, 0.0));
            if above > 0.0 && maxes.contains_key(&plan) && ((pat_max != -1.0 && pat_max - pat_used <= above) || (fam_max != -1.0 && fam_max - fam_used <= above)) {
                continue;
            }
            let contact = match cell_f64(&r[7]) as i64 {
                0 => {
                    if email_pref && !t(3).is_empty() {
                        t(3)
                    } else {
                        format!("Hm:{}", t(4))
                    }
                }
                2 => format!("Hm:{}", t(4)),
                3 => format!("Wk:{}", t(6)),
                4 => format!("Cell:{}", t(5)),
                5 => t(3),
                1 => "DoNotCall".into(),
                6 => "SeeNotes".into(),
                7 => "Mail".into(),
                _ => String::new(),
            };
            let address = if t(9).is_empty() { t(8) } else { format!("{}\r\n{}", t(8), t(9)) };
            let mut nums = [pat_max, fam_max, pat_used, fam_used, pat_pend, fam_pend, pat_max - pat_used - pat_pend, fam_max - fam_used - fam_pend, amt_planned].map(n2);
            // Negative amounts show as 0.00.
            for x in nums.iter_mut() {
                if x.replace(',', "").parse::<f64>().unwrap_or(0.0) < 0.0 {
                    *x = "0.00".into();
                }
            }
            let ind_max: f64 = nums[0].replace(',', "").parse().unwrap_or(0.0);
            let fam_max_v: f64 = nums[1].replace(',', "").parse().unwrap_or(0.0);
            let pair = |i: usize| {
                let ind = if ind_max <= 0.0 { String::new() } else { format!("I: {}{}", nums[i], if fam_max_v > 0.0 { "\r\n" } else { "" }) };
                let fam = if fam_max_v <= 0.0 { String::new() } else { format!("F: {}", nums[i + 1]) };
                ind + &fam
            };
            let mut cells = vec![t(1), t(2), contact.clone(), pair(0), pair(2), pair(4), pair(6), nums[8].clone(), t(18)];
            if o.clinics.enabled {
                cells.push(t(19));
            }
            let mut rawv = vec![pat_num.to_string(), t(1), t(2), contact, address, t(10), t(11), t(12)];
            rawv.extend(nums.iter().cloned());
            rawv.push(t(18));
            out.push(TreatFinderRow { pat_num, cells, raw: rawv });
        }
        Ok(out)
    }

    /// butPrint_Click / pd_PrintPage (landscape, logged "Treatment finder list printed"): "Treatment Finder" and
    /// whether patients without insurance are included, then the grid at its columns' widths (it has a horizontal
    /// scroll bar), the amounts right-aligned.
    pub fn treat_finder_print(o: &TreatFinderOpts, rows: &[TreatFinderRow]) -> crate::grid_print::GridPrint {
        use crate::grid_print::{ColAlign, GridPrint};
        let l = ColAlign::Left;
        let r = ColAlign::Right;
        let mut columns: Vec<(String, i32, ColAlign)> = [
            ("LName", 100, l),
            ("FName", 100, l),
            ("Contact", 120, l),
            ("Annual Max", 80, r),
            ("Amt Used", 70, r),
            ("Amt Pend", 70, r),
            ("Amt Rem", 70, r),
            ("Treat Plan", 70, r),
            ("Insurance Carrier", 225, l),
        ]
        .iter()
        .map(|(h, w, a)| (h.to_string(), *w, *a))
        .collect();
        if o.clinics.enabled {
            columns.push(("Clinic".into(), 120, l));
        }
        let sub = if o.include_no_ins { "Include patients without insurance" } else { "Only patients with insurance" };
        GridPrint {
            headings: vec![("Treatment Finder".into(), 13.0, true), (sub.into(), 10.0, true)],
            steps: vec![crate::sheets_fill::measure::font_height("Arial", 13.0, true), 20],
            columns,
            rows: rows.iter().map(|x| x.cells.clone()).collect(),
            landscape: true,
            ..Default::default()
        }
    }

    /// The export: the data table's columns (without the clinic) and values, tab separated.
    pub fn treat_finder_export(rows: &[TreatFinderRow]) -> String {
        let heads = [
            "PatNum", "LName", "FName", "contactMethod", "address", "City", "State", "Zip", "annualMaxInd", "annualMaxFam", "amountUsedInd", "amountUsedFam", "amountPendingInd",
            "amountPendingFam", "amountRemainingInd", "amountRemainingFam", "treatmentPlan", "carrierName",
        ];
        let mut s = heads.join("\t") + "\r\n";
        for r in rows {
            s += &r.raw.join("\t");
            s += "\r\n";
        }
        s
    }
}

/// For the date boxes.
pub fn treat_finder_date(d: Option<NaiveDate>) -> String {
    d.map(short_date_raw).unwrap_or_default()
}
