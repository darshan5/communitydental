//! Capitation Utilization, the Finance Charge Report, Insurance Overpaid and PPO Write-offs.
use super::*;
use crate::format::parse_short_date;
use crate::{fail, Result, Session};

/// The date boxes as text, parsed as 24.3's DateTime.TryParse / PIn.Date would.
fn date(t: &str) -> Option<NaiveDate> {
    parse_short_date(t).or_else(|| crate::format::parse_db_date(t))
}

#[derive(Clone, Debug, Default)]
pub struct CapitationOpts {
    pub date_start: String,
    pub date_end: String,
    pub carrier: String,
}

#[derive(Clone, Debug, Default)]
pub struct FinanceChargeOpts {
    pub date_from: String,
    pub date_to: String,
    pub provs: Option<Vec<i64>>,
    pub bill_types: Option<Vec<i64>>,
}

#[derive(Clone, Debug)]
pub struct InsOverpaidOpts {
    pub date_start: NaiveDate,
    pub date_end: NaiveDate,
    pub group_by_proc: bool,
    /// listClin with checkAllClin (clinics on).
    pub clinics: crate::clinics_reports::ClinicPick,
}

/// PPOWriteoffDateCalc: 0 InsPayDate, 1 ProcDate, 2 ClaimPayDate.
#[derive(Clone, Debug)]
pub struct PpoOpts {
    pub date1: NaiveDate,
    pub date2: NaiveDate,
    pub individual: bool,
    pub carrier: String,
    pub writeoff: u8,
}

impl Session {
    /// FormRpCapitation_Load: this month.
    pub fn rpt_capitation_defaults(&mut self) -> CapitationOpts {
        let t = self.today();
        let first = t.with_day(1).unwrap();
        let last = (first + chrono::Months::new(1)) - chrono::Duration::days(1);
        CapitationOpts { date_start: fmt_d(first), date_end: fmt_d(last), carrier: String::new() }
    }

    /// FormRpCapitation.ExecuteReport.
    pub fn rpt_capitation(&mut self, o: &CapitationOpts) -> Result<ReportOutput> {
        let (Some(a), Some(b)) = (date(&o.date_start), date(&o.date_end)) else { return fail("Please input a valid date.") };
        if o.carrier.trim().is_empty() {
            return fail("Carrier can not be blank. Please input a value for carrier.");
        }
        let med = self.rm_pref_bool("PracticeIsMedicalOnly")?;
        let mut q = "SELECT carrier.CarrierName,CONCAT(CONCAT(patSub.LName,', '),patSub.FName) ,patSub.SSN,CONCAT(CONCAT(patPat.LName,', '),patPat.FName) ,patPat.Birthdate,procedurecode.ProcCode,procedurecode.Descript".to_string();
        if !med {
            q += ",procedurelog.ToothNum,procedurelog.Surf";
        }
        q += &format!(
            ",procedurelog.ProcDate,procedurelog.ProcFee ,procedurelog.ProcFee-claimproc.WriteOff FROM procedurelog,patient AS patSub,patient AS patPat ,insplan,inssub,carrier,procedurecode,claimproc \
WHERE procedurelog.PatNum = patPat.PatNum AND claimproc.InsSubNum = inssub.InsSubNum AND procedurelog.ProcNum = claimproc.ProcNum AND claimproc.PlanNum = insplan.PlanNum AND claimproc.Status = 7 \
AND claimproc.NoBillIns = 0 AND inssub.Subscriber = patSub.PatNum AND insplan.CarrierNum = carrier.CarrierNum AND procedurelog.CodeNum = procedurecode.CodeNum \
AND carrier.CarrierName LIKE '%{}%' AND procedurelog.ProcDate >= {} AND procedurelog.ProcDate <= {} AND insplan.PlanType = 'c' AND procedurelog.ProcStatus = 2",
            o.carrier.replace('\\', "\\\\").replace('\'', "\\'"),
            qd(a),
            qd(b)
        );
        let rows = self.rm_rows(&q)?;
        let mut rep = Report::new("Capitation Utilization");
        // ReportComplex(true, true): landscape; no ReportName, no AddPageNum.
        rep.print.landscape = true;
        rep.print.no_page_num = true;
        rep.print.no_name = true;
        rep.named("", &["PracTitle", "Date"]);
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(format!("{} - {}", o.date_start, o.date_end));
        let mut qo = Query::new("");
        qo.col("Carrier", 150.0, Kind::Str).col("Subscriber", 120.0, Kind::Str).col("Subsc SSN", 70.0, Kind::Str).col("Patient", 120.0, Kind::Str).col("Pat DOB", 80.0, Kind::Date);
        qo.suppress = vec![0, 1, 2];
        if med {
            qo.col("Code", 140.0, Kind::Str).col("Proc Description", 120.0, Kind::Str).col("Date", 80.0, Kind::Date).col("UCR Fee", 60.0, Kind::Num).col("Co-Pay", 60.0, Kind::Num);
        } else {
            qo.col("Code", 50.0, Kind::Str).col("Proc Description", 120.0, Kind::Str).col("Tth", 30.0, Kind::Str).col("Surf", 40.0, Kind::Str).col("Date", 80.0, Kind::Date).col("UCR Fee", 70.0, Kind::Num).col("Co-Pay", 70.0, Kind::Num);
        }
        qo.rows = rows;
        rep.queries.push(qo);
        Ok(rep.output())
    }

    /// FormRpFinanceCharge_Load: the last run date in both boxes.
    pub fn rpt_finance_charge_defaults(&mut self) -> Result<FinanceChargeOpts> {
        let last = crate::format::parse_db_date(&self.rm_pref("FinanceChargeLastRun")?).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        Ok(FinanceChargeOpts { date_from: fmt_d(last), date_to: fmt_d(last), provs: None, bill_types: None })
    }

    /// FormRpFinanceCharge.butOK_Click (the report of finance charges already made).
    pub fn rpt_finance_charge(&mut self, o: &FinanceChargeOpts) -> Result<ReportOutput> {
        let ok = |t: &str| t.trim().is_empty() || date(t).is_some_and(|d| d.year() >= 1880);
        if !ok(&o.date_from) || !ok(&o.date_to) {
            return fail("Please fix data entry errors first.");
        }
        let min = NaiveDate::from_ymd_opt(1, 1, 1).unwrap();
        let a = date(&o.date_from).unwrap_or(min);
        let b = date(&o.date_to).unwrap_or(min);
        if b < a {
            return fail("To date cannot be before From date.");
        }
        let adj_type = self.rm_pref("FinanceChargeAdjustmentType")?.trim().parse::<i64>().unwrap_or(0);
        let provs = o.provs.clone().unwrap_or_default();
        let bills = o.bill_types.clone().unwrap_or_default();
        let mut q = format!(
            "SELECT patient.PatNum,CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI) PatName,patient.Preferred,adjustment.AdjAmt FROM patient \
INNER JOIN adjustment ON patient.PatNum=adjustment.PatNum AND adjustment.AdjDate BETWEEN {} AND {} AND adjustment.AdjType = {adj_type} ",
            qd(a),
            qd(b)
        );
        if !provs.is_empty() {
            q += &format!("AND patient.PriProv IN ({}) ", super::aging::join(&provs));
        }
        if !bills.is_empty() {
            q += &format!("AND patient.BillingType IN ({}) ", super::aging::join(&bills));
        }
        q += "ORDER BY patient.LName,patient.FName,AdjAmt DESC";
        let rows = self.rm_rows(&q)?;
        let mut rep = Report::new("Finance Charge Report");
        rep.named("Finance Charge Report", &["PracticeTitle", "Date SubTitle", "Provider Subtitle", "Billing Subtitle"]);
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(format!("{} - {}", fmt_d(a), fmt_d(b)));
        rep.sub(if provs.is_empty() {
            "All Providers".to_string()
        } else {
            self.report_providers()?.iter().filter(|p| provs.contains(&p.prov_num)).map(|p| p.abbr.clone()).collect::<Vec<_>>().join(", ")
        });
        rep.sub(if bills.is_empty() {
            "All Billing Types".to_string()
        } else {
            self.db
                .select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?
                .iter()
                .filter(|d| bills.contains(&d.def_num))
                .map(|d| d.item_name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        });
        let mut qo = Query::new(format!("Date: {}", fmt_d(self.today())));
        qo.col("PatNum", 75.0, Kind::Str).col("Patient Name", 180.0, Kind::Str).col("Preferred Name", 130.0, Kind::Str).col("Amount", 100.0, Kind::Num);
        qo.rows = rows;
        rep.queries.push(qo);
        Ok(rep.output())
    }

    /// FormRpInsOverpaid_Load: a month ago through today.
    pub fn rpt_ins_overpaid_defaults(&mut self) -> InsOverpaidOpts {
        let t = self.today();
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicPick::load(&mut self.db, &user).unwrap_or_default();
        InsOverpaidOpts { date_start: t.checked_sub_months(chrono::Months::new(1)).unwrap_or(t), date_end: t, group_by_proc: true, clinics }
    }

    /// FormRpInsOverpaid.butOK_Click with RpInsOverpaid.GetInsuranceOverpaid.
    pub fn rpt_ins_overpaid(&mut self, o: &InsOverpaidOpts) -> Result<ReportOutput> {
        o.clinics.check()?;
        let user = self.user.clone();
        let clin = o.clinics.nums(&mut self.db, &user)?;
        let clin_in = |t: &str| if clin.is_empty() { String::new() } else { format!("AND {t}.ClinicNum IN({}) ", clin.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")) };
        let (a, b) = (qd(o.date_start), qd(o.date_end));
        let mut q = format!(
            "SELECT CONCAT(patient.LName,', ',patient.FName) patname ,procedurelog.ProcDate ,SUM(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)) $sumfee ,cp.PayAmt $PaidAndWriteoff \
FROM procedurelog INNER JOIN ( SELECT claimproc.ProcNum ,claimproc.PatNum ,claimproc.ProcDate ,SUM(claimproc.InsPayAmt+claimproc.Writeoff) PayAmt FROM claimproc \
WHERE claimproc.Status IN (1,4,5,7) AND claimproc.ProcDate BETWEEN DATE({a}) AND DATE({b}) "
        );
        q += &clin_in("claimproc");
        q += if o.group_by_proc { "GROUP BY claimproc.ProcNum " } else { "GROUP BY claimproc.PatNum, claimproc.ProcDate " };
        q += "HAVING SUM(claimproc.InsPayAmt+claimproc.Writeoff)>0 ORDER BY NULL ) cp ";
        q += if o.group_by_proc { "ON cp.ProcNum=procedurelog.ProcNum " } else { "ON cp.PatNum = procedurelog.PatNum AND cp.ProcDate = procedurelog.ProcDate " };
        q += &format!("INNER JOIN patient ON patient.PatNum=procedurelog.PatNum WHERE procedurelog.ProcDate BETWEEN DATE({a}) AND DATE({b}) AND procedurelog.ProcStatus=2 AND procedurelog.ProcFee>=0 ");
        q += &clin_in("procedurelog");
        q += if o.group_by_proc { "GROUP BY procedurelog.ProcNum " } else { "GROUP BY procedurelog.PatNum, procedurelog.ProcDate " };
        q += "HAVING ROUND($sumfee,3) < ROUND($PaidAndWriteoff,3) ORDER BY patient.LName,patient.FName,procedurelog.ProcDate";
        let rows = self.rm_rows(&q)?;
        let mut rep = Report::new("Insurance Overpaid");
        rep.named("Insurance Overpaid", &["Practice Name", "Clinics"]);
        rep.sub(self.rm_pref("PracticeTitle")?);
        if o.clinics.enabled {
            rep.sub(o.clinics.subtitle("All Clinics"));
        }
        let mut qo = Query::new(fmt_d(self.today()));
        qo.col("Pat Name", 200.0, Kind::Str).col("Date", 90.0, Kind::Date).col("Fee", 100.0, Kind::Num).col("InsPaid+W/O", 120.0, Kind::Num);
        qo.rows = rows;
        rep.queries.push(qo);
        Ok(rep.output())
    }

    /// FormRpPPOwriteoffs_Load: last month, the write-off date from ReportsPPOwriteoffDefaultToProcDate.
    pub fn rpt_ppo_defaults(&mut self) -> Result<PpoOpts> {
        let t = self.today();
        let first = t.with_day(1).unwrap();
        let wo = match self.rm_pref("ReportsPPOwriteoffDefaultToProcDate")?.trim() {
            "0" => 0,
            "1" => 1,
            _ => 2,
        };
        Ok(PpoOpts { date1: first.checked_sub_months(chrono::Months::new(1)).unwrap(), date2: first - chrono::Duration::days(1), individual: true, carrier: String::new(), writeoff: wo })
    }

    /// FormRpPPOwriteoffs: ExecuteIndividual or ExecuteGroup with RpPPOwriteoff.GetWriteoffTable.
    pub fn rpt_ppo_writeoffs(&mut self, o: &PpoOpts) -> Result<ReportOutput> {
        if o.date2 < o.date1 {
            return fail("End date cannot be before start date.");
        }
        // 24.3 sets these session variables first and the query reads them.
        self.db.execute(
            &format!("SET @DateFrom={}, @DateTo={}, @CarrierName='%{}%'", qd(o.date1), qd(o.date2), o.carrier.replace('\\', "\\\\").replace('\'', "\\'")),
            (),
        )?;
        let (df, dt) = ("@DateFrom", "@DateTo");
        let carrier = "@CarrierName";
        let snap = "IFNULL(NULLIF(claimsnapshot.WriteOff, -1),0)";
        let sql = if o.individual {
            match o.writeoff {
                0 => format!("SELECT claimproc.DateCP, CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),patient.FName),' '),patient.MiddleI), carrier.CarrierName, provider.Abbr, SUM(claimproc.FeeBilled), -SUM(claimproc.WriteOff), SUM(claimproc.FeeBilled-claimproc.WriteOff) 'PPO Fee', claimproc.ClaimNum FROM claimproc INNER JOIN insplan ON claimproc.PlanNum = insplan.PlanNum AND insplan.PlanType='p' INNER JOIN patient ON claimproc.PatNum = patient.PatNum INNER JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum AND carrier.CarrierName LIKE {carrier} INNER JOIN provider ON provider.ProvNum = claimproc.ProvNum WHERE claimproc.Status IN (1,4) AND DATE(claimproc.DateCP) >= {df} AND DATE(claimproc.DateCP) <= {dt} GROUP BY claimproc.ClaimNum ORDER BY claimproc.DateCP"),
                1 => format!("SELECT claimproc.ProcDate, CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),patient.FName),' '),patient.MiddleI), carrier.CarrierName, provider.Abbr, SUM(claimproc.FeeBilled), -SUM(claimproc.WriteOff), SUM(claimproc.FeeBilled-claimproc.WriteOff) 'PPO Fee', claimproc.ClaimNum FROM claimproc INNER JOIN insplan ON claimproc.PlanNum = insplan.PlanNum AND insplan.PlanType='p' INNER JOIN patient ON claimproc.PatNum = patient.PatNum INNER JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum AND carrier.CarrierName LIKE {carrier} INNER JOIN provider ON provider.ProvNum = claimproc.ProvNum WHERE claimproc.Status IN (1,4,0) AND DATE(claimproc.ProcDate) >= {df} AND DATE(claimproc.ProcDate) <= {dt} GROUP BY claimproc.ClaimNum ORDER BY claimproc.ProcDate"),
                _ => format!("SELECT claimsnapshot.DateTEntry, CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),patient.FName),' '),patient.MiddleI), carrier.CarrierName, provider.Abbr, SUM(claimproc.FeeBilled), -SUM({snap}), SUM(IF(claimproc.Status=0,0,{snap}-claimproc.WriteOff)), SUM(claimproc.FeeBilled -IF(claimproc.Status=0,{snap},claimproc.WriteOff)) 'PPO Fee', claimproc.ClaimNum FROM claimproc INNER JOIN insplan ON insplan.PlanNum=claimProc.PlanNum AND insplan.PlanType='p' INNER JOIN patient ON patient.PatNum=claimProc.PatNum INNER JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum AND carrier.CarrierName LIKE {carrier} INNER JOIN provider ON provider.ProvNum=claimProc.ProvNum INNER JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum AND DATE(claimsnapshot.DateTEntry) BETWEEN {df} AND {dt} WHERE claimproc.Status IN (1,4,0) GROUP BY claimproc.ClaimNum ORDER BY claimsnapshot.DateTEntry"),
            }
        } else {
            match o.writeoff {
                0 => format!("SELECT carrier.CarrierName, SUM(claimproc.FeeBilled), -SUM(claimproc.WriteOff), SUM(claimproc.FeeBilled-claimproc.WriteOff) 'PPO Fee', claimproc.ClaimNum FROM claimproc INNER JOIN insplan ON claimproc.PlanNum = insplan.PlanNum AND insplan.PlanType='p' INNER JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum AND carrier.CarrierName LIKE {carrier} WHERE claimproc.Status IN (1,4) AND DATE(claimproc.DateCP) >= {df} AND DATE(claimproc.DateCP) <= {dt} GROUP BY carrier.CarrierNum ORDER BY carrier.CarrierName"),
                1 => format!("SELECT carrier.CarrierName, SUM(claimproc.FeeBilled), -SUM(claimproc.WriteOff), SUM(claimproc.FeeBilled-claimproc.WriteOff) 'PPO Fee', claimproc.ClaimNum FROM claimproc INNER JOIN insplan ON claimproc.PlanNum = insplan.PlanNum AND insplan.PlanType='p' INNER JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum AND carrier.CarrierName LIKE {carrier} WHERE claimproc.Status IN (1,4,0) AND DATE(claimproc.ProcDate) >= {df} AND DATE(claimproc.ProcDate) <= {dt} GROUP BY carrier.CarrierNum ORDER BY carrier.CarrierName"),
                _ => format!("SELECT carrier.CarrierName, SUM(claimproc.FeeBilled), -SUM({snap}), SUM(IF(claimproc.Status=0,0,{snap}-claimproc.WriteOff)), SUM(claimproc.FeeBilled -IF(claimproc.Status=0,{snap},claimproc.WriteOff)) 'PPO Fee', claimproc.ClaimNum FROM claimproc INNER JOIN insplan on claimproc.PlanNum = insplan.PlanNum AND insplan.PlanType='p' INNER JOIN carrier on carrier.CarrierNum = insplan.CarrierNum AND carrier.CarrierName LIKE {carrier} INNER JOIN claimsnapshot on claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum AND DATE(claimsnapshot.DateTEntry) >= {df} AND DATE(claimsnapshot.DateTEntry) <= {dt} WHERE claimproc.Status IN (1,4,0) GROUP BY carrier.CarrierNum ORDER BY carrier.CarrierName"),
            }
        };
        let rows = self.rm_rows(&sql)?;
        let mut rep = Report::new("PPO Write-offs");
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(format!("{} - {}", fmt_d(o.date1), fmt_d(o.date2)));
        rep.sub(if o.individual { "Individual Claims" } else { "Group by Carrier" });
        if !o.carrier.is_empty() {
            rep.sub(format!("Carrier like: {}", o.carrier));
            if !o.individual {
                rep.sub(format!("Carrier like: {}", o.carrier));
            }
        }
        let claim_pay = o.writeoff == 2;
        let mut qo = Query::new(if o.individual { String::new() } else { format!("Date: {}", fmt_d(self.today())) });
        if o.individual {
            qo.col("Date", 80.0, Kind::Date).col("Patient", 120.0, Kind::Str).col("Carrier", 150.0, Kind::Str).col("Provider", 60.0, Kind::Str);
        } else {
            qo.col("Carrier", 180.0, Kind::Str);
        }
        qo.col("Stand Fee", 80.0, Kind::Num);
        if claim_pay {
            qo.col("Write-off Estimate", 80.0, Kind::Num).col("Write-off Adjustment", 80.0, Kind::Num);
        } else {
            qo.col("Write-off", 80.0, Kind::Num);
        }
        qo.col("PPO Fee", 80.0, Kind::Num);
        let ppo_col = qo.cols.len() - 1;
        qo.rows = rows;
        if !qo.rows.is_empty() {
            if o.individual {
                rep.footer.push("Totals:".into());
            }
            rep.footer.push(if claim_pay { "PPO Fee (Stand Fee + Write-off Estimate + Write-off Adjustment)".into() } else { "PPO Fee (Stand Fee + Write-off)".into() });
            rep.footer.push(fmt_c(qo.sum(ppo_col)));
        }
        // As 24.3 prints it: no ReportName; the group summary (PPO Fee summed) under Stand Fee for individual
        // claims, with "Totals:" left of the Stand Fee total and no page number; under PPO Fee when grouped.
        rep.print.no_name = true;
        rep.print.no_page_num = o.individual;
        rep.named("", &["PracTitle", "Date SubTitle", "Claims", "Carrier", "Carrier"]);
        let mut st = crate::report_daily::QStyle::default();
        let bold = crate::report_complex::Font::tahoma(9.0, true);
        if o.individual {
            st.sum_labels.push(("Stand Fee".into(), "Totals:".into(), crate::report_complex::SummaryOrientation::West, bold.clone()));
        }
        let label = if claim_pay { "PPO Fee (Stand Fee + Write-off Estimate + Write-off Adjustment)" } else { "PPO Fee (Stand Fee + Write-off)" };
        let column = if o.individual { "Stand Fee" } else { "PPO Fee" };
        st.group_sums.push((label.into(), column.into(), "PPO Fee".into(), fmt_c(qo.sum(ppo_col)), bold, 0, 50));
        qo.style = Some(st);
        rep.queries.push(qo);
        Ok(rep.output())
    }
}
