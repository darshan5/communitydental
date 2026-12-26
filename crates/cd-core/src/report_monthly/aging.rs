//! Aging of A/R (FormRpAging, RpAging) and the Insurance Aging Report (FormRpInsAging, RpInsAging).
use super::aging_sql::AgingSql;
use super::*;
use crate::format::parse_short_date;
use crate::{fail, Result, Session};

/// The Aging of A/R window's boxes.
#[derive(Clone, Debug)]
pub struct AgingOpts {
    pub date: String,
    pub wo_aged: bool,
    pub has_date_last_pay: bool,
    pub group_by_fam: bool,
    pub only_neg: bool,
    pub include_neg: bool,
    pub exclude_inactive: bool,
    pub bad_address: bool,
    pub exclude_archive: bool,
    pub include_ins_no_bal: bool,
    pub only_ins_no_bal: bool,
    pub age_pat_pay_plan_payments: bool,
    pub exclude_income_transfers: bool,
    /// None: all billing types.
    pub bill_types: Option<Vec<i64>>,
    /// None: all providers.
    pub provs: Option<Vec<i64>>,
    /// 0 any, 1 over 30, 2 over 60, 3 over 90.
    pub age: u8,
    /// The clinic list (clinics on).
    pub clinics: crate::clinics_reports::ClinicList,
}

impl Default for AgingOpts {
    fn default() -> Self {
        AgingOpts {
            date: String::new(),
            wo_aged: false,
            has_date_last_pay: false,
            group_by_fam: true,
            only_neg: false,
            include_neg: false,
            exclude_inactive: false,
            bad_address: false,
            exclude_archive: false,
            include_ins_no_bal: false,
            only_ins_no_bal: false,
            age_pat_pay_plan_payments: false,
            exclude_income_transfers: false,
            bill_types: None,
            provs: None,
            age: 0,
            clinics: Default::default(),
        }
    }
}

/// RpAgingParamObject, the part the queries read.
#[derive(Clone, Debug, Default)]
struct Rpo {
    as_of: NaiveDate,
    is_historic: bool,
    wo_aged: bool,
    has_date_last_pay: bool,
    group_by_fam: bool,
    only_neg: bool,
    include_neg: bool,
    exclude_inactive: bool,
    bad_address: bool,
    exclude_archive: bool,
    include_ins_no_bal: bool,
    only_ins_no_bal: bool,
    for_ins_aging: bool,
    age_pat_pay_plan_payments: bool,
    ins_pay_wo_combined: bool,
    exclude_income_transfers: bool,
    bill_types: Vec<i64>,
    provs: Vec<i64>,
    age: u8,
    /// Clinics on: patient.ClinicNum IN these.
    clinic_nums: Option<Vec<i64>>,
}

const AGE_SUBS: [&str; 4] = ["Any Balance", "Over 30 Days", "Over 60 Days", "Over 90 Days"];

impl Session {
    /// The Aging of A/R window as it opens: the date box (today, blank before aging has ever run).
    pub fn rpt_aging_defaults(&mut self) -> Result<AgingOpts> {
        let last = self.rm_pref("DateLastAging")?;
        let ran = crate::format::parse_db_date(&last).is_some_and(|d| d.year() >= 1880);
        let clinics = crate::clinics_reports::ClinicList::load(&mut self.db, &self.user)?;
        Ok(AgingOpts { date: if ran { fmt_d(self.today()) } else { String::new() }, clinics, ..Default::default() })
    }

    /// RpAging.GetQueryString.
    fn rpt_aging_query(&mut self, r: &Rpo) -> Result<String> {
        let show_pat_num = self.rm_pref_bool("ReportsShowPatNum")?;
        let mut q = "SELECT ".to_string();
        if r.for_ins_aging {
            q += "patient.PatNum, ";
        }
        q += if show_pat_num {
            "CONCAT(patient.PatNum,' - ',patient.LName,', ',patient.FName,' ',patient.MiddleI)"
        } else {
            "CONCAT(patient.LName,', ',patient.FName,' ',patient.MiddleI)"
        };
        q += " patName,guarAging.Bal_0_30,guarAging.Bal_31_60,guarAging.Bal_61_90,guarAging.BalOver90,guarAging.BalTotal,\
guarAging.InsWoEst,guarAging.InsPayEst,guarAging.BalTotal-guarAging.InsPayEst-guarAging.InsWoEst AS $pat";
        q += if r.has_date_last_pay { ",'' blankCol,guarAging.DateLastPay " } else { " " };
        let sql = self.aging_sql(&AgingSql {
            as_of: r.as_of,
            family_pat_nums: String::new(),
            is_historic: r.is_historic,
            is_ins_pay_wo_combined: r.ins_pay_wo_combined,
            has_date_last_pay: r.has_date_last_pay,
            is_group_by_guar: r.group_by_fam,
            is_wo_aged: r.wo_aged,
            do_age_pat_pay_plan_payments: r.age_pat_pay_plan_payments,
            do_exclude_income_transfers: r.exclude_income_transfers,
        })?;
        q += &format!("FROM ({sql}) guarAging INNER JOIN patient ON patient.PatNum=guarAging.PatNum ");
        let mut ands: Vec<String> = vec![];
        if !r.for_ins_aging {
            let mut ors: Vec<&str> = vec![];
            if r.include_neg || r.only_neg {
                ors.push("guarAging.BalTotal <= -0.005");
            }
            if r.include_ins_no_bal || r.only_ins_no_bal {
                ors.push("((ABS(guarAging.InsPayEst) >= 0.005 OR ABS(guarAging.InsWoEst) >= 0.005) AND guarAging.Bal_0_30 < 0.005 AND guarAging.Bal_31_60 < 0.005 AND guarAging.Bal_61_90 < 0.005 AND guarAging.BalOver90 < 0.005)");
            }
            if !r.only_neg && !r.only_ins_no_bal {
                ors.push("guarAging.BalOver90 >= 0.005");
                if r.age <= 2 {
                    ors.push("guarAging.Bal_61_90 >= 0.005");
                }
                if r.age <= 1 {
                    ors.push("guarAging.Bal_31_60 >= 0.005");
                }
                if r.age == 0 {
                    ors.push("guarAging.Bal_0_30 >= 0.005");
                }
            }
            ands.push(format!("({})", ors.join(" OR ")));
        }
        if r.exclude_inactive {
            ands.push("patient.PatStatus != 2".into());
        }
        if r.exclude_archive {
            ands.push("patient.PatStatus != 3".into());
        }
        if r.bad_address {
            ands.push("patient.Zip != ''".into());
        }
        if !r.bill_types.is_empty() {
            ands.push(format!("patient.BillingType IN ({})", join(&r.bill_types)));
        }
        if !r.provs.is_empty() {
            ands.push(format!("patient.PriProv IN ({})", join(&r.provs)));
        }
        if let Some(c) = &r.clinic_nums {
            ands.push(format!("patient.ClinicNum IN ({})", join(c)));
        }
        if !ands.is_empty() {
            q += &format!("WHERE {} ", ands.join(" AND "));
        }
        q += "ORDER BY patient.LName,patient.FName";
        Ok(q)
    }

    fn rpt_as_of(&mut self, date: &str) -> Result<(NaiveDate, bool)> {
        if !date.trim().is_empty() && parse_short_date(date).is_none() {
            return fail("Invalid date.");
        }
        let today = self.today();
        let d = parse_short_date(date).filter(|d| d.year() >= 1880).unwrap_or(today);
        Ok((d, d != today))
    }

    /// FormRpAging.butOK_Click.
    pub fn rpt_aging(&mut self, o: &AgingOpts) -> Result<ReportOutput> {
        if o.bill_types.as_ref().is_some_and(|v| v.is_empty()) {
            return fail("At least one billing type must be selected.");
        }
        if o.provs.as_ref().is_some_and(|v| v.is_empty()) {
            return fail("At least one provider must be selected.");
        }
        o.clinics.check()?;
        let (as_of, hist) = self.rpt_as_of(&o.date)?;
        let clinic_nums = if o.clinics.enabled { Some(o.clinics.nums(&mut self.db)?) } else { None };
        let r = Rpo {
            as_of,
            is_historic: hist,
            wo_aged: o.wo_aged,
            has_date_last_pay: o.has_date_last_pay,
            group_by_fam: o.group_by_fam,
            only_neg: o.only_neg,
            include_neg: o.include_neg,
            exclude_inactive: o.exclude_inactive,
            bad_address: o.bad_address,
            exclude_archive: o.exclude_archive,
            include_ins_no_bal: o.include_ins_no_bal,
            only_ins_no_bal: o.only_ins_no_bal,
            age_pat_pay_plan_payments: o.age_pat_pay_plan_payments,
            exclude_income_transfers: o.exclude_income_transfers,
            bill_types: o.bill_types.clone().unwrap_or_default(),
            provs: o.provs.clone().unwrap_or_default(),
            age: o.age,
            clinic_nums,
            ..Default::default()
        };
        let sql = self.rpt_aging_query(&r)?;
        let mut rows = self.rm_rows(&sql)?;
        let mut rep = Report::new("AGING OF ACCOUNTS RECEIVABLE");
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(format!("As of {}", o.date));
        rep.sub(AGE_SUBS[o.age as usize]);
        rep.sub(match &o.bill_types {
            None => "All Billing Types".to_string(),
            Some(v) => {
                let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?;
                defs.iter().filter(|d| v.contains(&d.def_num)).map(|d| d.item_name.clone()).collect::<Vec<_>>().join(", ")
            }
        });
        rep.sub(match &o.provs {
            None => "All Providers".to_string(),
            Some(v) => {
                let provs = self.report_providers()?;
                provs.iter().filter(|p| v.contains(&p.prov_num)).map(|p| p.abbr.clone()).collect::<Vec<_>>().join(", ")
            }
        });
        rep.sub(o.clinics.subtitle());
        rep.print.title_name = "Aging Report".into();
        rep.named("AGING OF ACCOUNTS RECEIVABLE REPORT", &["PracTitle", "AsOf", ["Balance", "Over30", "Over60", "Over90"][o.age as usize], if o.bill_types.is_none() { "AllBillingTypes" } else { "" }, "Providers", "Clinics"]);
        // The write-off column is left out when write-offs are aged and every family's is zero.
        let mut wo_included = true;
        if o.wo_aged && rows.iter().all(|r| r[6].f().abs() <= 0.005) {
            for r in &mut rows {
                r.remove(6);
            }
            wo_included = false;
        }
        let mut q = Query::new(format!("Date {}", fmt_d(self.today())));
        q.col(if o.group_by_fam { "Guarantor" } else { "Patient" }, if o.wo_aged { 135.0 } else { 140.0 }, Kind::Str);
        for h in ["0-30 Days", "31-60 Days", "61-90 Days", "> 90 Days", "Total"] {
            q.col(h, 80.0, Kind::Num);
        }
        if wo_included {
            q.col(&format!("-W/O {}", if o.wo_aged { "Change" } else { "Est" }), if o.wo_aged { 85.0 } else { 80.0 }, Kind::Num);
        }
        q.col("-Ins Est", 80.0, Kind::Num);
        q.col("=Patient", 80.0, Kind::Num);
        if o.has_date_last_pay {
            q.col("", 10.0, Kind::Str);
            q.col("Last Pay Date", 90.0, Kind::Date);
        }
        q.rows = rows;
        rep.queries.push(q);
        Ok(rep.output())
    }
}

/// The Insurance Aging window's boxes.
#[derive(Clone, Debug)]
pub struct InsAgingOpts {
    pub date: String,
    pub group_by_fam: bool,
    pub bill_types: Option<Vec<i64>>,
    pub provs: Option<Vec<i64>>,
    pub age: u8,
    /// "Only show patients with outstanding claims" (the carrier and group breakdown).
    pub detailed: bool,
    pub carrier: String,
    pub group_name: String,
    /// The clinic list (clinics on).
    pub clinics: crate::clinics_reports::ClinicList,
}

impl Default for InsAgingOpts {
    fn default() -> Self {
        InsAgingOpts { date: String::new(), group_by_fam: true, bill_types: None, provs: None, age: 0, detailed: false, carrier: String::new(), group_name: String::new(), clinics: Default::default() }
    }
}

impl Session {
    pub fn rpt_ins_aging_defaults(&mut self) -> Result<InsAgingOpts> {
        let a = self.rpt_aging_defaults()?;
        Ok(InsAgingOpts { date: a.date, clinics: a.clinics, ..Default::default() })
    }

    /// FormRpInsAging.butOK_Click with RpInsAging.GetInsAgingTable.
    pub fn rpt_ins_aging(&mut self, o: &InsAgingOpts) -> Result<ReportOutput> {
        if o.bill_types.as_ref().is_some_and(|v| v.is_empty()) {
            return fail("At least one billing type must be selected.");
        }
        if o.provs.as_ref().is_some_and(|v| v.is_empty()) {
            return fail("At least one provider must be selected.");
        }
        o.clinics.check()?;
        let (as_of, hist) = self.rpt_as_of(&o.date)?;
        let ins_clinics = if o.clinics.enabled { o.clinics.nums(&mut self.db)? } else { vec![] };
        let r = Rpo {
            as_of,
            is_historic: hist,
            group_by_fam: o.group_by_fam,
            ins_pay_wo_combined: false,
            bill_types: o.bill_types.clone().unwrap_or_default(),
            provs: o.provs.clone().unwrap_or_default(),
            age: o.age,
            wo_aged: true,
            include_neg: true,
            for_ins_aging: true,
            include_ins_no_bal: true,
            clinic_nums: if o.clinics.enabled { Some(ins_clinics.clone()) } else { None },
            ..Default::default()
        };
        let detailed = o.detailed;
        let a = qd(as_of);
        let thirty = qd(as_of - chrono::Duration::days(30));
        let sixty = qd(as_of - chrono::Duration::days(60));
        let ninety = qd(as_of - chrono::Duration::days(90));
        let pg = if o.group_by_fam { "guar" } else { "patient" };
        let show_pat_num = self.rm_pref_bool("ReportsShowPatNum")?;
        let mut c = "SELECT guarAging.PatNum,".to_string();
        c += if show_pat_num {
            "CONCAT(guarAging.PatNum,' - ',guarAging.LName,', ',guarAging.FName,' ',guarAging.MiddleI)"
        } else {
            "CONCAT(guarAging.LName,', ',guarAging.FName,' ',guarAging.MiddleI)"
        };
        c += " PatName,";
        if detailed {
            c += "guarAging.CarrierName,guarAging.CarrierNum,guarAging.GroupName,guarAging.PlanNum,";
        }
        c += &format!(
            "guarAging.InsPayEst_0_30,guarAging.InsPayEst_31_60,guarAging.InsPayEst_61_90,guarAging.InsPayEst_90,guarAging.InsPayEst_Total FROM ( SELECT {pg}.PatNum,{pg}.LName,{pg}.FName,{pg}.MiddleI,"
        );
        if detailed {
            c += "carrier.CarrierName,carrier.CarrierNum,insplan.GroupName,insplan.PlanNum,";
        }
        c += &format!(
            "SUM(CASE WHEN cp.ProcDate >= {thirty} THEN cp.InsPayEst ELSE 0 END) InsPayEst_0_30, SUM(CASE WHEN cp.ProcDate < {thirty} AND cp.ProcDate >= {sixty} THEN cp.InsPayEst ELSE 0 END) InsPayEst_31_60, \
SUM(CASE WHEN cp.ProcDate < {sixty} AND cp.ProcDate >= {ninety} THEN cp.InsPayEst ELSE 0 END) InsPayEst_61_90, SUM(CASE WHEN cp.ProcDate < {ninety} THEN cp.InsPayEst ELSE 0 END) InsPayEst_90, \
SUM(cp.InsPayEst) InsPayEst_Total FROM claimproc cp INNER JOIN patient ON patient.PatNum=cp.PatNum"
        );
        if o.group_by_fam {
            c += " INNER JOIN patient guar ON patient.Guarantor=guar.PatNum";
        }
        if detailed {
            c += " LEFT JOIN insplan ON insplan.PlanNum=cp.PlanNum LEFT JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum";
        }
        c += &format!(" WHERE cp.Status IN (0,1) AND cp.ProcDate <= {a} AND (cp.Status = 0 OR (cp.Status = 1 AND cp.DateCP > {a})) ");
        if detailed {
            if !o.carrier.trim().is_empty() {
                c += &format!("AND (carrier.CarrierNum IS NULL OR carrier.CarrierName LIKE '%{}%') ", o.carrier.replace('\'', "''"));
            }
            if !o.group_name.trim().is_empty() {
                c += &format!("AND (insplan.GroupName IS NULL OR insplan.GroupName LIKE '%{}%') ", o.group_name.replace('\'', "''"));
            }
        }
        if !r.bill_types.is_empty() {
            c += &format!("AND {pg}.BillingType IN ({}) ", join(&r.bill_types));
        }
        if !r.provs.is_empty() {
            c += &format!("AND {pg}.PriProv IN ({}) ", join(&r.provs));
        }
        if !ins_clinics.is_empty() {
            c += &format!("AND {pg}.ClinicNum IN ({}) ", join(&ins_clinics));
        }
        c += &format!("GROUP BY {pg}.PatNum");
        if detailed {
            c += ",carrier.CarrierName,insplan.GroupName";
        }
        c += ") guarAging WHERE (ABS(guarAging.InsPayEst_0_30) > 0.005 OR ABS(guarAging.InsPayEst_31_60) > 0.005 OR ABS(guarAging.InsPayEst_61_90) > 0.005 \
OR ABS(guarAging.InsPayEst_90) > 0.005 OR ABS(guarAging.InsPayEst_Total) > 0.005) ORDER BY guarAging.LName,guarAging.FName";
        let ins = self.rm_rows(&c)?;
        // The new table's columns: PatName,[CarrierName,GroupName],InsPayEst x5, PatBal x5, InsWoChange, PatBalEst.
        let off = if detailed { 3 } else { 1 };
        let ins_cols = if detailed { 5 } else { 1 }; // where InsPayEst_0_30 is in the query row
        #[derive(Clone)]
        struct Row {
            v: Vec<Raw>,
        }
        let width = off + 5 + 7;
        let mut by_pat: Vec<(i64, Row)> = vec![];
        let mut detail_rows: Vec<Row> = vec![];
        for ir in &ins {
            let mut v = vec![Raw::Null; width];
            v[0] = ir[1].clone();
            if detailed {
                v[1] = ir[2].clone();
                v[2] = ir[4].clone();
            }
            for k in 0..5 {
                v[off + k] = ir[ins_cols + 1 + k].clone();
            }
            let pat = ir[0].f() as i64;
            let row = Row { v };
            match by_pat.iter_mut().find(|x| x.0 == pat) {
                Some(x) => x.1 = row.clone(),
                None => by_pat.push((pat, row.clone())),
            }
            detail_rows.push(row);
        }
        if !detailed {
            let rq = self.rpt_aging_query(&r)?;
            let reg = self.rm_rows(&rq)?;
            // reg columns: PatNum, patName, 0-30, 31-60, 61-90, >90, Total, InsWoEst, InsPayEst, $pat
            for g in &reg {
                let pat = g[0].f() as i64;
                if let Some(x) = by_pat.iter_mut().find(|x| x.0 == pat) {
                    let v = &mut x.1.v;
                    let ins = |k: usize, v: &Vec<Raw>| v[off + k].f();
                    let b = [g[2].f() - ins(0, v), g[3].f() - ins(1, v), g[4].f() - ins(2, v), g[5].f() - ins(3, v), g[6].f() - ins(4, v)];
                    for (k, x) in b.iter().enumerate() {
                        v[off + 5 + k] = Raw::F(*x);
                    }
                    v[off + 10] = Raw::F(g[7].f());
                    v[off + 11] = Raw::F(b[4] - g[7].f());
                } else {
                    let mut v = vec![Raw::Null; width];
                    v[0] = g[1].clone();
                    for k in 0..5 {
                        v[off + k] = Raw::F(0.0);
                        v[off + 5 + k] = Raw::F(g[2 + k].f());
                    }
                    v[off + 10] = Raw::F(g[7].f());
                    v[off + 11] = Raw::F(g[6].f() - g[7].f() - g[8].f());
                    by_pat.push((pat, Row { v }));
                }
            }
            // OrderBy PatName (stable).
            by_pat.sort_by(|a, b| crate::format::compare_codes(&a.1.v[0].text(), &b.1.v[0].text()));
        }
        let source: Vec<Row> = if detailed { detail_rows } else { by_pat.into_iter().map(|x| x.1).collect() };
        let mut out: Vec<Vec<Raw>> = vec![];
        for row in source {
            let v = &row.v;
            let f = |i: usize| v.get(i).map_or(0.0, Raw::f);
            let ins_total = f(off + 4);
            let pat_total = f(off + 9) + ins_total;
            if pat_total <= -0.005 {
                out.push(v.clone());
                continue;
            }
            let wo = f(off + 10);
            let b = [f(off + 5) + f(off), f(off + 6) + f(off + 1), f(off + 7) + f(off + 2), f(off + 8) + f(off + 3)];
            if (ins_total.abs() > 1e-7 || wo.abs() > 1e-7) && b.iter().all(|x| *x < 0.005) {
                out.push(v.clone());
                continue;
            }
            if b[3] >= 0.005 || (o.age <= 2 && b[2] >= 0.005) || (o.age <= 1 && b[1] >= 0.005) || (o.age == 0 && b[0] >= 0.005) {
                out.push(v.clone());
            }
        }
        if detailed {
            for v in &mut out {
                v.truncate(off + 5);
            }
        }
        let mut rep = Report::new("Insurance Aging Report");
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(format!("As of {}", fmt_d(as_of)));
        rep.sub(AGE_SUBS[o.age as usize]);
        rep.sub(match &o.bill_types {
            None => "All Billing Types".to_string(),
            Some(v) => {
                let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?;
                defs.iter().filter(|d| v.contains(&d.def_num)).map(|d| d.item_name.clone()).collect::<Vec<_>>().join(", ")
            }
        });
        rep.sub(match &o.provs {
            None => "All Providers".to_string(),
            Some(v) => self.report_providers()?.iter().filter(|p| v.contains(&p.prov_num)).map(|p| p.abbr.clone()).collect::<Vec<_>>().join(", "),
        });
        rep.sub(o.clinics.subtitle());
        rep.print.title_name = "InsAging".into();
        rep.print.landscape = true;
        rep.named("Insurance Aging Report", &["PracTitle", "AsOf", ["Balance", "Over30", "Over60", "Over90"][o.age as usize], if o.bill_types.is_none() { "AllBillingTypes" } else { "" }, "Providers", "Clinics"]);
        let mut q = Query::new(format!("Date {}", fmt_d(self.today())));
        q.col(if o.group_by_fam { "Guarantor" } else { "Patient" }, 150.0, Kind::Str);
        if detailed {
            q.col("Carrier", 220.0, Kind::Str);
            q.col("Group Name", 160.0, Kind::Str);
        }
        for (h, w) in [("Ins Pay\r\nEst 0-30", 75.0), ("Ins Pay\r\nEst 31-60", 75.0), ("Ins Pay\r\nEst 61-90", 70.0), ("Ins Pay\r\nEst >90", 75.0), ("Ins Pay\r\nEst Total", 80.0)] {
            q.col(h, w, Kind::Num);
        }
        if !detailed {
            for (h, w) in [
                ("Pat Est\r\nBal 0-30", 75.0),
                ("Pat Est\r\nBal 31-60", 75.0),
                ("Pat Est\r\nBal 61-90", 70.0),
                ("Pat Est\r\nBal >90", 75.0),
                ("Pat Est\r\nBal Total", 80.0),
                ("-W/O\r\nChange", 70.0),
                ("=Pat Est\r\nAmt Due", 80.0),
            ] {
                q.col(h, w, Kind::Num);
            }
        }
        q.rows = out;
        rep.queries.push(q);
        Ok(rep.output())
    }
}

pub(crate) fn join(v: &[i64]) -> String {
    v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
}
