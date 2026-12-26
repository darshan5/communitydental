//! Net Production Detail (FormRpNetProdDetail, RpProdInc.GetNetProductionDetailDataSet): every completed procedure,
//! production adjustment and received claim procedure in the range with its UCR, write-offs, adjustment and net
//! production. From Reports it opens on "Transactional Today".
use crate::format::short_date_raw;
use crate::report::ReportOutput;
use crate::report_daily::{qc, text_rows, Kind, Layout, Query};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Duration, NaiveDate};

#[derive(Clone, Debug)]
pub struct NetProdOpts {
    /// radioTransactionalToday (else Historical, with the date range).
    pub today_only: bool,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Providers.GetListReports.
    pub provs: Vec<Provider>,
    pub all_provs: bool,
    pub prov_sel: Vec<usize>,
    pub periods: Vec<PayPeriod>,
    pub period: i64,
    /// The clinic list (clinics on).
    pub clinics: crate::clinics_reports::ClinicPick,
}

impl Session {
    /// FormProduction_Load: the providers and this pay period's dates (else the last week).
    pub fn net_prod_open(&mut self, today_only: bool) -> Result<NetProdOpts> {
        let provs = self.daily_providers()?;
        let periods = self.db.select::<PayPeriod>("ORDER BY DateStart", ())?;
        let today = self.today();
        let mut o = NetProdOpts { today_only, from: today, to: today, provs, all_provs: false, prov_sel: vec![], periods, period: -1, clinics: crate::clinics_reports::ClinicPick::load(&mut self.db, &self.user)? };
        self.net_prod_this_period(&mut o);
        Ok(o)
    }

    /// SetDateRange (This Period).
    pub fn net_prod_this_period(&self, o: &mut NetProdOpts) {
        let today = self.today();
        o.period = if o.periods.is_empty() { -1 } else { Session::pay_period_for(&o.periods, today) as i64 };
        match o.periods.get(o.period.max(0) as usize).filter(|_| o.period >= 0) {
            Some(p) => {
                o.from = p.date_start;
                o.to = p.date_stop;
            }
            None => {
                o.from = today - Duration::days(7);
                o.to = today;
            }
        }
    }

    /// butLeft / butRight.
    pub fn net_prod_step(&self, o: &mut NetProdOpts, forward: bool) {
        let n = o.periods.len() as i64;
        if forward && o.period < n - 1 {
            o.period += 1;
        } else if !forward && o.period > 0 {
            o.period -= 1;
        } else {
            return;
        }
        let p = &o.periods[o.period as usize];
        o.from = p.date_start;
        o.to = p.date_stop;
    }

    /// butOK_Click: its checks (on the date boxes, even for Transactional Today), then RunNetProductionDetail.
    pub fn net_prod_run(&mut self, o: &NetProdOpts) -> Result<ReportOutput> {
        if !o.all_provs && o.prov_sel.is_empty() {
            return fail("At least one provider must be selected.");
        }
        o.clinics.check()?;
        if o.to < o.from {
            return fail("To date cannot be before From date.");
        }
        let today = self.today();
        let use_snapshot = self.db.pref("NetProdDetailUseSnapshotToday")?.as_deref() == Some("1");
        if o.from != today && o.to == today && !use_snapshot {
            return fail("Cannot run this report for a date range with today's date.  This is due to a preference in report setup for calculating writeoffs by snapshot.");
        }
        let (from, to) = if o.today_only { (today, today) } else { (o.from, o.to) };
        let provs: Vec<i64> = if o.all_provs { o.provs.iter().map(|p| p.prov_num).collect() } else { o.prov_sel.iter().map(|i| o.provs[*i].prov_num).collect() };
        let has_provs = !o.all_provs && !provs.is_empty();
        let list = provs.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        // whereProv then whereClin (any clinics listed: clinics on).
        let clinic_nums: Vec<i64> = o.clinics.report_clinics(&mut self.db, &self.user)?.iter().map(|c| c.clinic_num).collect();
        let cl = clinic_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let wp = |t: &str| {
            let mut w = if has_provs { format!("AND {t}.ProvNum IN ({list}) ") } else { String::new() };
            if !clinic_nums.is_empty() {
                w += &format!("AND {t}.ClinicNum IN ({cl}) ");
            }
            w
        };
        let d = |x: NaiveDate| format!("'{}'", x.format("%Y-%m-%d"));
        let (f, t) = (d(from), d(to));
        let c = ProcStat::C.0;
        let production = if from == today && to == today && !use_snapshot {
            format!(
                "SELECT 'Procedure Completed' AS TranType,procedurelog.ProvNum,procedurelog.ClinicNum,procedurelog.PatNum,procedurelog.ProcNum,procedurelog.DateComplete AS CalendarDate, procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits) AS UCR, IFNULL(NULLIF(writeoffs.WriteOffEst, -1),0) AS OrigEstWO, 0 AS EstVsActualWO, 0 AS Adjustment, procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)-IFNULL(NULLIF(writeoffs.WriteOffEst, -1),0) AS NPR FROM procedurelog LEFT JOIN ( SELECT DISTINCT claimproc.ProcNum,IFNULL(NULLIF(claimproc.WriteOffEst, -1),0) AS WriteOffEst FROM claimproc INNER JOIN procedurelog ON claimproc.ProcNum=procedurelog.ProcNum INNER JOIN patplan ON claimproc.PatNum=patplan.PatNum AND claimproc.InsSubNum=patplan.InsSubNum AND patplan.Ordinal=1 WHERE procedurelog.DateComplete={} AND claimproc.Status!={} ) writeoffs ON procedurelog.ProcNum=writeoffs.ProcNum WHERE procedurelog.ProcStatus={c} AND procedurelog.DateComplete BETWEEN {f} AND {t} {}",
                d(today),
                ClaimProcStatus::Preauth.0,
                wp("procedurelog")
            )
        } else {
            format!(
                "SELECT 'Procedure Completed' AS TranType,procedurelog.ProvNum,procedurelog.ClinicNum,procedurelog.PatNum,procedurelog.ProcNum,procedurelog.DateComplete AS CalendarDate, procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits) AS UCR, IFNULL(NULLIF(snapshot.OrigEstWO, -1),0) AS OrigEstWO, 0 AS EstVsActualWO, 0 AS Adjustment, procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)-IFNULL(NULLIF(snapshot.OrigEstWO, -1),0) AS NPR FROM procedurelog LEFT JOIN ( SELECT procedurelog.ProcNum,claimsnapshot.Writeoff AS OrigEstWO FROM procedurelog INNER JOIN claimproc ON procedurelog.ProcNum=claimproc.ProcNum INNER JOIN claimsnapshot ON claimproc.ClaimProcNum=claimsnapshot.ClaimProcNum WHERE ProcStatus={c} AND procedurelog.DateComplete BETWEEN {f} AND {t} ) snapshot ON procedurelog.ProcNum=snapshot.ProcNum WHERE procedurelog.ProcStatus={c} AND procedurelog.DateComplete BETWEEN {f} AND {t} {}",
                wp("procedurelog")
            )
        };
        let bad_debt = self.db.pref("BadDebtAdjustmentTypes")?.filter(|x| !x.is_empty()).unwrap_or_else(|| "0".into());
        let adjustments = format!(
            "SELECT 'Prod Adjustment' AS TranType,adjustment.ProvNum, adjustment.ClinicNum, adjustment.PatNum, adjustment.ProcNum, adjustment.DateEntry AS CalendarDate, 0 AS UCR, 0 AS OrigEstWO, 0 AS EstVsActualWO, adjustment.AdjAmt AS Adjustment, adjustment.AdjAmt AS NPR FROM adjustment WHERE adjustment.AdjType NOT IN ({bad_debt}) {} AND adjustment.DateEntry BETWEEN {f} AND {t} ",
            wp("adjustment")
        );
        let writeoffs = format!(
            "SELECT 'Claim Received' AS TranType,claimproc.ProvNum,claimproc.ClinicNum,claimproc.PatNum,claimproc.ProcNum,claimproc.DateSuppReceived AS CalendarDate, 0 AS UCR, 0 AS OrigEstWO, IFNULL(NULLIF(claimsnapshot.Writeoff, -1), 0)-claimproc.writeoff AS EstVsActualWO, 0 AS Adjustment, IFNULL(NULLIF(claimsnapshot.Writeoff, -1), 0)-claimproc.writeoff AS NPR FROM claimproc LEFT JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum WHERE claimproc.DateSuppReceived BETWEEN {f} AND {t} {}",
            wp("claimproc")
        );
        let sql = format!(
            "SELECT TranType, CalendarDate, IF(clinic.IsHidden,CONCAT(clinic.Abbr,'(hidden)'),clinic.Abbr) AS ClinicName, details.PatNum, CONCAT(patient.Lname, ', ', patient.FName) AS PatName, procedurecode.ProcCode, CONCAT(provider.Lname, ', ', provider.FName) AS ProvName, UCR, OrigEstWO, EstVsActualWO, Adjustment, NPR FROM ( {production} UNION ALL {adjustments} UNION ALL {writeoffs} ) details LEFT JOIN clinic ON clinic.ClinicNum=details.ClinicNum LEFT JOIN patient ON patient.PatNum=details.PatNum LEFT JOIN procedurelog ON procedurelog.ProcNum=details.ProcNum LEFT JOIN provider ON provider.ProvNum=details.ProvNum LEFT JOIN procedurecode on procedurecode.CodeNum=procedurelog.CodeNum WHERE NOT (UCR=0 AND OrigEstWO=0 AND EstVsActualWO=0 AND Adjustment=0 AND NPR=0) ORDER BY TranType,CalendarDate,PatNum"
        );
        let rows = text_rows(&mut self.db, &sql)?;
        let names: Vec<String> = ["TranType", "CalendarDate", "ClinicName", "PatNum", "PatName", "ProcCode", "ProvName", "UCR", "OrigEstWO", "EstVsActualWO", "Adjustment", "NPR"].iter().map(|x| x.to_string()).collect();
        let cols = vec![
            qc("Type", 80.0, Kind::Str),
            qc("Date", 70.0, Kind::Date),
            qc("Clinic", 70.0, Kind::Str),
            qc("PatNum", 70.0, Kind::Str),
            qc("Patient", 70.0, Kind::Str),
            qc("ProcCode", 90.0, Kind::Str),
            qc("Provider", 80.0, Kind::Str),
            qc("UCR", 80.0, Kind::Num),
            qc("OrigEstWO", 100.0, Kind::Num),
            qc("EstVsActualWO", 80.0, Kind::Num),
            qc("Adjustment", 80.0, Kind::Num),
            qc("NPR", 80.0, Kind::Num),
        ];
        // The columns in Tahoma 8 (AddColumn(..., font)).
        let query = Query { title: String::new(), names, rows, cols, group: 1, split: None, summaries: vec![], negative_summary: false, style: Some(crate::report_daily::QStyle::default().cols(8.0, false)) };
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let date = if o.today_only { short_date_raw(today) } else { format!("{} - {}", short_date_raw(from), short_date_raw(to)) };
        let provs_sub = if o.all_provs { "All Providers".to_string() } else { o.prov_sel.iter().map(|i| o.provs[*i].abbr.clone()).collect::<Vec<_>>().join(", ") };
        let mut subtitles = vec![practice, date, provs_sub];
        if o.clinics.enabled {
            subtitles.push(o.clinics.subtitle("All Clinics (includes hidden)"));
        }
        // ReportComplex(true, true): landscape.
        let print = crate::report_daily::PrintOpts { name: if o.today_only { "Provider Payroll Transactional Detailed Today".to_string() } else { "Provider Payroll Transactional Detailed".to_string() }, sub_names: ["PracName", "Date", "Providers", "Clinics"].iter().map(|x| x.to_string()).collect(), landscape: true, ..Default::default() };
        Ok(Layout { title: "Provider Payroll Transactional Report".into(), subtitles, queries: vec![query], print }.render())
    }
}
