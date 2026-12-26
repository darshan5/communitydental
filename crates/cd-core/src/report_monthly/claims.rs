//! Claims Not Sent (FormRpClaimNotSent's Run Report) and Procedures Not Billed to Insurance (FormRpProcNotBilledIns's
//! report).
use super::*;
use crate::{fail, Result, Session};

#[derive(Clone, Debug)]
pub struct ClaimsNotSentOpts {
    pub date_from: NaiveDate,
    pub date_to: NaiveDate,
    /// ClaimNotSentStatuses: 0 All, 1 Primary, 2 Secondary, 3 Holding.
    pub filter: u8,
    /// comboClinicMulti (All with hidden, Unassigned), clinics on.
    pub clinics: crate::clinics_reports::ClinicCombo,
}

pub const CLAIMS_NOT_SENT_FILTERS: [&str; 4] = ["All", "Primary", "Secondary", "Holding"];

#[derive(Clone, Debug)]
pub struct ProcNotBilledOpts {
    pub date_from: NaiveDate,
    pub date_to: NaiveDate,
    pub include_medical: bool,
    /// EnumShowProcsBeforeIns: 0 None, 1 All, 2 Effective.
    pub before_ins: u8,
    pub show_in_process: bool,
    pub proc_codes: String,
    pub only_codes: bool,
    pub exclude_codes: bool,
    /// comboClinics (All with hidden, Unassigned), clinics on.
    pub clinics: crate::clinics_reports::ClinicCombo,
}

pub const PROCS_BEFORE_INS: [&str; 3] = [
    "Only show procedures completed after insurance added.",
    "Include all procedures completed before insurance added.",
    "Include procedures completed within insurance effective dates.",
];

impl Session {
    pub fn rpt_claims_not_sent_defaults(&mut self) -> ClaimsNotSentOpts {
        let t = self.today();
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicCombo::load(&mut self.db, &user, true, true, true, "Unassigned").unwrap_or_default();
        ClaimsNotSentOpts { date_from: t - chrono::Duration::days(7), date_to: t, filter: 0, clinics }
    }

    /// FormRpClaimNotSent.butRunReport_Click with RpClaimNotSent.GetClaimsNotSent (claim types spelled out).
    pub fn rpt_claims_not_sent(&mut self, o: &ClaimsNotSentOpts) -> Result<ReportOutput> {
        if o.date_to < o.date_from {
            return fail("End date cannot be before start date.");
        }
        let user = self.user.clone();
        let clin = o.clinics.nums(&mut self.db, &user)?;
        if o.clinics.enabled && clin.is_empty() {
            return fail("At least one clinic must be selected.");
        }
        let on = o.clinics.enabled;
        let where_clin = if on && !clin.is_empty() { format!(" AND claim.ClinicNum IN({})", clin.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")) } else { String::new() };
        let all = "AND claim.ClaimStatus IN ('U','H','W','I')";
        let filter = match o.filter {
            1 => format!("AND claim.ClaimType='P' {all}"),
            2 => format!("AND claim.ClaimType='S' {all}"),
            3 => "AND claim.ClaimStatus IN('H','I')".to_string(),
            _ => all.to_string(),
        };
        let q = format!(
            "SELECT {}claim.DateService,(CASE WHEN claim.ClaimType='P' THEN 'Primary' WHEN claim.ClaimType='S' THEN 'Secondary' WHEN claim.ClaimType='Cap' THEN 'Capitation' ELSE claim.ClaimType END) AS ClaimType,\
(CASE WHEN claim.ClaimStatus='U' THEN 'Unsent' WHEN claim.ClaimStatus='H' THEN 'Hold' WHEN claim.ClaimStatus='I' THEN 'InProc' WHEN claim.ClaimStatus='W' THEN 'WaitQ' ELSE claim.ClaimStatus END) AS ClaimStatus, \
CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),patient.FName),' '),patient.MiddleI) as 'Patient Name',carrier.CarrierName,claim.ClaimFee,GROUP_CONCAT(procedurecode.ProcCode SEPARATOR ', ') ProcCodes,claim.ClaimNum,claim.PatNum \
FROM patient INNER JOIN claim ON claim.PatNum=patient.PatNum INNER JOIN claimproc ON claimproc.ClaimNum=claim.ClaimNum INNER JOIN procedurelog ON procedurelog.ProcNum=claimproc.ProcNum \
INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum INNER JOIN insplan ON insplan.PlanNum=claim.PlanNum INNER JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum{} \
WHERE claim.DateService >= {} AND claim.DateService <= {}{where_clin}{filter} GROUP BY claim.ClaimNum ORDER BY claim.DateService",
            if on { "clinic.Abbr AS 'Clinic'," } else { "" },
            if on { " LEFT JOIN clinic ON clinic.ClinicNum=claim.ClinicNum" } else { "" },
            qd(o.date_from),
            qd(o.date_to)
        );
        let rows = self.rm_rows(&q)?;
        let mut rep = Report::new("Claims Not Sent");
        if on {
            rep.sub(o.clinics.selected_string());
        }
        let mut qo = Query::new(format!("Date: {}", fmt_d(self.today())));
        if on {
            qo.col("Clinic", 60.0, Kind::Str);
        }
        qo.col("Date", 85.0, Kind::Date)
            .col("Type", 90.0, Kind::Str)
            .col("Claim Status", 100.0, Kind::Str)
            .col("Patient Name", 150.0, Kind::Str)
            .col("Insurance Carrier", 150.0, Kind::Str)
            .col("Amount", 90.0, Kind::Num)
            .col("Proc Codes", 90.0, Kind::Str);
        qo.rows = rows;
        rep.queries.push(qo);
        Ok(rep.output())
    }

    pub fn rpt_proc_not_billed_defaults(&mut self) -> ProcNotBilledOpts {
        let t = self.today();
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicCombo::load(&mut self.db, &user, true, true, true, "Unassigned").unwrap_or_default();
        ProcNotBilledOpts { date_from: t, date_to: t, include_medical: false, before_ins: 0, show_in_process: false, proc_codes: String::new(), only_codes: false, exclude_codes: false, clinics }
    }

    /// FormRpProcNotBilledIns: RefreshReport (RpProcNotBilledIns.GetProcsNotBilled and the code filter) as printed.
    pub fn rpt_proc_not_billed(&mut self, o: &ProcNotBilledOpts) -> Result<ReportOutput> {
        if (o.exclude_codes || o.only_codes) && o.proc_codes.is_empty() {
            return fail("Please enter the procedure codes you want to filter.");
        }
        if !o.exclude_codes && !o.only_codes && !o.proc_codes.is_empty() {
            return fail("At least one checkbox (Only or Exclude) must be checked.");
        }
        let (mut from, mut to) = (o.date_from, o.date_to);
        if from > to {
            from = NaiveDate::from_ymd_opt(1, 1, 1).unwrap();
            to = NaiveDate::from_ymd_opt(9999, 12, 31).unwrap();
        }
        // ValidateFields: with nothing picked, All is selected.
        let mut combo = o.clinics.clone();
        let user = self.user.clone();
        if combo.enabled && combo.nums(&mut self.db, &user)?.is_empty() {
            combo.select_all();
        }
        let clin = combo.nums(&mut self.db, &user)?;
        let show_pat_num = self.rm_pref_bool("ReportsShowPatNum")?;
        let mut q = "SELECT ".to_string();
        q += if show_pat_num {
            "CONCAT(CAST(patient.PatNum AS CHAR),'-',patient.LName,', ',patient.FName,' ',patient.MiddleI)"
        } else {
            "CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI)"
        };
        q += &format!(
            " PatientName, CASE WHEN procmultivisit.ProcMultiVisitNum IS NULL THEN 'C' ELSE 'C/P' END Stat, procedurelog.ProcDate,'' Descript, \
procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits) procFee, procedurelog.ProcNum,procedurelog.ClinicNum,patient.PatNum,procedurelog.CodeNum FROM patient \
INNER JOIN patplan ON patplan.PatNum=patient.PatNum INNER JOIN procedurelog ON procedurelog.PatNum=patient.PatNum AND procedurelog.ProcFee>0 AND procedurelog.procstatus=2 \
AND procedurelog.ProcDate BETWEEN {} AND {} INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum INNER JOIN inssub ON inssub.InsSubNum=patplan.InsSubNum ",
            qd(from),
            qd(to)
        );
        if o.before_ins == 2 {
            q += "AND procedurelog.ProcDate >= inssub.DateEffective AND procedurelog.ProcDate <= CASE WHEN YEAR(inssub.DateTerm) > 1880 THEN inssub.DateTerm ELSE ADDDATE(CURDATE(),INTERVAL 1 YEAR) END ";
        }
        q += "INNER JOIN insplan ON insplan.PlanNum=inssub.PlanNum ";
        if !o.include_medical {
            q += "AND insplan.IsMedical=0 ";
        }
        q += if o.before_ins == 0 { "INNER JOIN" } else { "LEFT JOIN" };
        q += " claimproc ON claimproc.ProcNum=procedurelog.ProcNum AND claimproc.PlanNum=insplan.PlanNum LEFT JOIN procmultivisit ON procmultivisit.ProcNum=procedurelog.ProcNum AND procmultivisit.IsInProcess=1 WHERE (";
        q += "(claimproc.NoBillIns=0 AND claimproc.Status=6) ";
        if o.before_ins != 0 {
            q += " OR (procedurecode.NoBillIns=0 AND claimproc.ClaimProcNum IS NULL)";
        }
        q += ")";
        if !o.show_in_process {
            q += " AND procmultivisit.ProcMultiVisitNum IS NULL";
        }
        if !clin.is_empty() {
            q += &format!(" AND procedurelog.ClinicNum IN ({})", clin.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        q += " GROUP BY procedurelog.ProcNum ORDER BY patient.LName,patient.FName,patient.PatNum,procedurelog.ProcDate";
        let rows = self.rm_rows(&q)?;
        let codes: std::collections::HashMap<i64, (String, String)> =
            self.db.select::<ProcedureCode>("", ())?.into_iter().map(|c| (c.code_num, (c.proc_code, c.descript))).collect();
        let wanted: Vec<String> = o.proc_codes.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        let mut out = vec![];
        for mut r in rows {
            let code = r[8].f() as i64;
            let (pc, desc) = codes.get(&code).cloned().unwrap_or_default();
            r[3] = Raw::S(desc);
            let listed = wanted.contains(&pc);
            if (!listed && o.only_codes) || (listed && o.exclude_codes) {
                continue;
            }
            out.push(r);
        }
        let mut rep = Report::new("Procedures Not Billed to Insurance");
        rep.named("Procedures Not Billed to Insurance", &["Practice Name", "Report Dates", "Clinics"]);
        rep.sub(self.rm_pref("PracticeTitle")?);
        let fmt = |d: NaiveDate| if d.year() < 2 { "1/1/0001".to_string() } else { fmt_d(d) };
        // The range picker's To date carries 23:59:59, so it never equals From and both dates always show.
        rep.sub(format!("{} - {}", fmt(from), fmt(to)));
        if combo.enabled {
            rep.sub(format!("Clinics: {}", combo.selected_string()));
        }
        let mut qo = Query::new(fmt_d(self.today()));
        qo.col("Patient Name", 200.0, Kind::Str).col("Stat", 50.0, Kind::Str).col("Procedure Date", 100.0, Kind::Date).col("Procedure Description", 300.0, Kind::Str).col("Amount", 90.0, Kind::Num);
        qo.rows = out;
        rep.queries.push(qo);
        Ok(rep.output())
    }
}
