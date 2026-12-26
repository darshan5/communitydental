//! Overcharged Payment Plans (FormRpDPPOvercharged's report, RpDPPOvercharged.GetDPPOvercharged). Its Fix button, which
//! inserts pay plan charges, is not ported.
use super::*;
use crate::{fail, Result, Session};

pub type DppOvercharged = ProcOverpaidOpts;

impl Session {
    /// FormRpDPPOvercharged's Load: the Procedure Overpaid defaults with the clinic picker on All (IsAllSelected).
    pub fn rpt_dpp_defaults(&mut self) -> DppOvercharged {
        let mut o = self.rpt_proc_overpaid_defaults();
        o.clinics.select_all();
        o
    }

    pub fn rpt_dpp_overcharged(&mut self, o: &DppOvercharged) -> Result<ReportOutput> {
        if o.date_from > o.date_to {
            return fail("Please fix the dates.");
        }
        let link_amt = "CASE payplanlink.LinkType WHEN 1 THEN adjustment.AdjAmt WHEN 2 THEN procedurelog.ProcFee*GREATEST(1,procedurelog.BaseUnits+procedurelog.UnitQty)\
+COALESCE(sumprocadj.SumProcAdj,0)-COALESCE(sumins.SumIns,0) ELSE 0 END";
        let clin_on = o.clinics.enabled;
        // The clinic column (clinics on) sits after the provider and moves the later columns by one.
        let c = if clin_on { 1 } else { 0 };
        let clin_col = if clin_on { "IF(clinic.IsHidden=0,COALESCE(clinic.Abbr,'unassigned'),COALESCE(CONCAT(clinic.Abbr,'(hidden)'),'unassigned')) AS 'clinicAbbr'," } else { "" };
        let mut q = format!(
            "SELECT payplan.DatePayPlanStart,CONCAT(pat.LName,', ',pat.FName) AS 'patientName',CONCAT(guar.LName,', ',guar.FName) AS 'guarName',provider.Abbr AS 'provAbbr',{clin_col}\
CASE payplanlink.LinkType WHEN 1 THEN 'adjustment' WHEN 2 THEN procedurecode.ProcCode ELSE '' END AS 'description',IF(payplanlink.AmountOverride!=0,'X','') AS 'overridden',\
CASE payplanlink.LinkType WHEN 1 THEN adjustment.AdjAmt WHEN 2 THEN ROUND(procedurelog.ProcFee*GREATEST(1,procedurelog.BaseUnits+procedurelog.UnitQty)+COALESCE(sumprocadj.SumProcAdj,0)\
-COALESCE(sumins.SumIns,0),2) ELSE 0 END AS 'patPortion',COALESCE(sumsplitoutside.SumSplitOutside,0) AS 'patPaidOutsidePlan',\
IF(payplanlink.AmountOverride!=0,payplanlink.AmountOverride,ROUND({link_amt}-COALESCE(sumsplitoutside.SumSplitOutside,0),2)) AS 'patPortionOnPlan',\
COALESCE(sumpayplancharge.SumPayPlanCharge,0) AS 'planDebits',ABS(LEAST(ROUND(IF(payplanlink.AmountOverride!=0,payplanlink.AmountOverride,{link_amt}-COALESCE(sumsplitoutside.SumSplitOutside,0))\
-COALESCE(sumpayplancharge.SumPayPlanCharge,0),2),0)) AS 'amtOvercharged',COALESCE(sumsplitonplan.SumSplitOnPlan,0) AS 'patPaidOnPlan',\
ABS(LEAST(ROUND(IF(payplanlink.AmountOverride!=0,payplanlink.AmountOverride,{link_amt}-COALESCE(sumsplitoutside.SumSplitOutside,0))-COALESCE(sumsplitonplan.SumSplitOnPlan,0),2),0)) AS 'amtOverpaid',\
pat.PatNum,payplan.PayPlanNum,provider.ProvNum,COALESCE(clinic.ClinicNum,0) AS 'ClinicNum',payplan.Guarantor,payplanlink.LinkType,payplanlink.FKey FROM payplanlink \
LEFT JOIN payplan ON payplan.PayPlanNum=payplanlink.PayPlanNum LEFT JOIN patient pat ON pat.PatNum=payplan.PatNum LEFT JOIN patient guar ON guar.PatNum=payplan.Guarantor \
LEFT JOIN procedurelog ON procedurelog.ProcNum=payplanlink.FKey AND payplanlink.LinkType=2 LEFT JOIN adjustment ON adjustment.AdjNum=payplanlink.FKey AND payplanlink.LinkType=1 \
LEFT JOIN provider ON provider.ProvNum=procedurelog.ProvNum OR provider.ProvNum=adjustment.ProvNum LEFT JOIN clinic ON clinic.ClinicNum=procedurelog.ClinicNum OR clinic.ClinicNum=adjustment.ClinicNum \
LEFT JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum LEFT JOIN (SELECT adjustment.ProcNum,SUM(adjustment.AdjAmt) AS 'SumProcAdj' FROM adjustment GROUP BY adjustment.ProcNum) AS sumprocadj \
ON sumprocadj.ProcNum=procedurelog.ProcNum LEFT JOIN (SELECT claimproc.ProcNum,SUM(CASE WHEN claimproc.Status IN (1,4,7,5) THEN claimproc.InsPayAmt+claimproc.WriteOff \
WHEN claimproc.Status IN (0,6,8,9) THEN claimproc.InsPayEst+CASE WHEN claimproc.WriteOffEstOverride!=-1 THEN claimproc.WriteOffEstOverride WHEN claimproc.WriteOffEst!=-1 THEN claimproc.WriteOffEst \
ELSE 0 END ELSE 0 END) AS 'SumIns' FROM claimproc GROUP BY claimproc.ProcNum) AS sumins ON sumins.ProcNum=procedurelog.ProcNum LEFT JOIN (SELECT paysplit.ProcNum,paysplit.AdjNum,\
SUM(paysplit.SplitAmt) AS 'SumSplitOutside' FROM paysplit WHERE paysplit.PayPlanNum=0 AND paysplit.PayPlanChargeNum=0 GROUP BY paysplit.ProcNum,paysplit.AdjNum) AS sumsplitoutside \
ON (payplanlink.LinkType=2 AND sumsplitoutside.ProcNum=payplanlink.FKey) OR (payplanlink.LinkType=1 AND sumsplitoutside.AdjNum=payplanlink.FKey) LEFT JOIN (SELECT paysplit.ProcNum,\
paysplit.AdjNum,paysplit.PayPlanNum,SUM(paysplit.SplitAmt) AS 'SumSplitOnPlan' FROM paysplit GROUP BY paysplit.ProcNum,paysplit.AdjNum,paysplit.PayPlanNum) AS sumsplitonplan \
ON ((sumsplitonplan.ProcNum=payplanlink.FKey AND payplanlink.LinkType=2) OR (sumsplitonplan.AdjNum=payplanlink.FKey AND payplanlink.LinkType=1)) AND sumsplitonplan.PayPlanNum=payplanlink.PayPlanNum \
LEFT JOIN (SELECT payplancharge.FKey,payplancharge.LinkType,SUM(payplancharge.Principal) AS 'SumPayPlanCharge' FROM payplancharge WHERE payplancharge.ChargeType=0 \
GROUP BY payplancharge.FKey,payplancharge.LinkType) AS sumpayplancharge ON sumpayplancharge.FKey=payplanlink.FKey AND sumpayplancharge.LinkType=payplanlink.LinkType \
WHERE payplan.DatePayPlanStart BETWEEN {} AND {}",
            qd(o.date_from),
            qd(o.date_to)
        );
        if o.pat_num != 0 {
            q += &format!(" AND payplan.PatNum={}", o.pat_num);
        }
        let all = self.rm_rows(&q)?;
        let provs = match &o.provs {
            Some(p) => p.clone(),
            None => self.report_providers()?.iter().map(|p| p.prov_num).collect(),
        };
        // Plans whose debits exceed what the patient owes on them.
        let user = self.user.clone();
        let clins = o.clinics.nums(&mut self.db, &user)?;
        let plan = |r: &Vec<Raw>| r[14 + c].f() as i64;
        let over = |p: i64| {
            let debits: f64 = all.iter().filter(|r| plan(r) == p).map(|r| r[9 + c].f()).sum();
            let owed: f64 = all.iter().filter(|r| plan(r) == p).map(|r| r[8 + c].f()).sum();
            debits > owed
        };
        let mut rows: Vec<&Vec<Raw>> = all
            .iter()
            .filter(|r| over(plan(r)) && r[10 + c].f() > 0.0000001 && (clins.is_empty() || clins.contains(&(r[16 + c].f() as i64))) && (provs.is_empty() || provs.contains(&(r[15 + c].f() as i64))))
            .collect();
        let date = |r: &Vec<Raw>| crate::format::parse_db_date(&r[0].text());
        rows.sort_by(|a, b| date(a).cmp(&date(b)).then(plan(a).cmp(&plan(b))));
        let mut rep = Report::new("Overcharged Payment Plans");
        rep.sub(self.rm_pref("PracticeTitle")?);
        // The range picker's To date carries 23:59:59, so it never equals From and both dates always show.
        rep.sub(format!("{} - {}", fmt_d(o.date_from), fmt_d(o.date_to)));
        if o.pat_num > 0 {
            if let Some(p) = self.db.select::<Patient>("WHERE PatNum = ?", (o.pat_num,))?.into_iter().next() {
                rep.sub(crate::format::name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i));
            }
        }
        rep.sub(match &o.provs {
            None => "All Providers".to_string(),
            Some(p) => {
                let all = self.db.select::<Provider>("", ())?;
                let names: Vec<String> = p
                    .iter()
                    .map(|n| {
                        all.iter().rev().find(|x| x.prov_num == *n).map(|x| if x.suffix.is_empty() { format!("{} {}", x.f_name, x.l_name) } else { format!("{} {}, {}", x.f_name, x.l_name, x.suffix) }).unwrap_or_default()
                    })
                    .collect();
                format!("For Providers: {}", names.join(","))
            }
        });
        if clin_on {
            rep.sub(o.clinics.selected_string());
        }
        let mut qo = Query::new(fmt_d(self.today()));
        qo.col("Start Date", 71.0, Kind::Date).col("Patient", 115.0, Kind::Str).col("Guarantor", 115.0, Kind::Str).col("Provider", 70.0, Kind::Str);
        if clin_on {
            qo.col("Clinic", 70.0, Kind::Str);
        }
        qo.col("Description", 70.0, Kind::Str)
            .col("Over-ridden", 41.0, Kind::Str)
            .col("Pat\r\nPortion", 70.0, Kind::Num)
            .col("Pat Paid Outside Plan", 78.0, Kind::Num)
            .col("Pat Portion On Plan", 70.0, Kind::Num)
            .col("Plan\r\nDebits", 70.0, Kind::Num)
            .col("Overcharged", 78.0, Kind::Num)
            .col("Pat Paid On Plan", 70.0, Kind::Num)
            .col("Pat Overpaid", 70.0, Kind::Num);
        qo.rows = rows.into_iter().cloned().collect();
        // ReportComplex(true, true): landscape; Over-ridden centered; three columns added in Tahoma 9 bold.
        rep.print.landscape = true;
        let mut subs = vec!["Practice Name", "Report Dates"];
        if rep.subtitles.len() == 4 + usize::from(clin_on) {
            subs.push("Patient");
        }
        subs.push("Providers");
        subs.push("Clinics");
        rep.named("Overcharged Payment Plans", &subs);
        let mut st = crate::report_daily::QStyle::default();
        st.aligns.push(("Over-ridden".into(), crate::report_complex::Align(crate::report_complex::VAlign::Middle, crate::report_complex::HAlign::Center)));
        for c in ["Pat Portion On Plan", "Overcharged", "Pat Overpaid"] {
            st.col_fonts.push((c.into(), crate::report_complex::Font::tahoma(9.0, true)));
        }
        qo.style = Some(st);
        rep.queries.push(qo);
        Ok(rep.output())
    }
}
