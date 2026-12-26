//! Production and Income: RunMonthly / RunAnnual (GetMonthlyData, GetAnnualData and their data sets), clinics off.
use crate::report::ReportOutput;
use crate::report_daily::prod_inc::{ProdIncMode, ProdIncOpts};
use crate::report_daily::{cell_date, cell_f64, n2, qc, text_rows, Kind, Layout, Query};
use crate::{Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, NaiveDate};

fn sqld(d: NaiveDate) -> String {
    d.format("'%Y-%m-%d'").to_string()
}

/// POut.DateT: a date and time in quotes.
fn sqldt(d: NaiveDate, end: bool) -> String {
    if end {
        d.format("'%Y-%m-%d 23:59:59'").to_string()
    } else {
        d.format("'%Y-%m-%d 00:00:00'").to_string()
    }
}

/// One source table: (date, amount columns).
struct Src {
    /// (date, clinic, amounts).
    rows: Vec<(Option<NaiveDate>, i64, Vec<f64>)>,
}

impl Src {
    fn load(s: &mut Session, sql: &str, date: usize, clinic: usize, amts: &[usize]) -> Result<Src> {
        let rows = text_rows(&mut s.db, sql)?;
        Ok(Src { rows: rows.iter().map(|r| (cell_date(&r[date]), crate::report_daily::cell_text(&r[clinic]).parse().unwrap_or(0), amts.iter().map(|i| cell_f64(&r[*i])).collect())).collect() })
    }

    /// The sums of the amount columns for rows whose date passes the test (and of one clinic, for the clinic rows).
    fn sum(&self, keep: impl Fn(NaiveDate) -> bool, clinic: Option<i64>) -> Vec<f64> {
        let n = self.rows.first().map_or(0, |r| r.2.len());
        let mut v = vec![0.0; n.max(2)];
        for (d, c, a) in &self.rows {
            if clinic.is_some_and(|x| x != *c) {
                continue;
            }
            let d = d.unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
            if keep(d) {
                for (i, x) in a.iter().enumerate() {
                    v[i] += x;
                }
            }
        }
        v
    }
}

/// decimal.ToString(): the value with as many decimals as it needs (here at most what the sources had).
fn dec_text(x: f64) -> String {
    let r = (x * 10000.0).round() / 10000.0;
    let s = format!("{:.4}", r);
    let s = s.trim_end_matches('0');
    let s = s.strip_suffix('.').unwrap_or(s);
    if s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

impl Session {
    /// The data sets GetMonthlyProdIncDataSet (by_day) and GetAnnualProdIncDataSet (by month) make.
    fn prod_inc_sources(&mut self, o: &ProdIncOpts, from: NaiveDate, to: NaiveDate, by_day: bool) -> Result<[Src; 7]> {
        let provs: Vec<i64> = if o.all_provs { o.provs_all.iter().map(|p| p.prov_num).collect() } else { o.prov_sel.iter().map(|i| o.provs[*i].prov_num).collect() };
        let list = provs.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let some = !o.all_provs && !provs.is_empty();
        let clinic_nums = o.clinics.nums(&mut self.db, &self.user)?;
        let all_clinics = o.clinics.has_all(&mut self.db, &self.user)?;
        let cl = clinic_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let filter_clin = !all_clinics && !clinic_nums.is_empty();
        // whereProv then whereClin (clinics on, All not covering every clinic).
        let w = |col: &str| {
            let mut t = if some { format!(" AND {col}.ProvNum IN ({list}) ") } else { String::new() };
            if filter_clin {
                t += &format!(" AND {col}.ClinicNum IN ({cl}) ");
            }
            t
        };
        let (fd, td) = (sqld(from), sqld(to));
        let day = |col: &str| if by_day { format!("YEAR({col}),MONTH({col}),DAY({col})") } else { format!("YEAR({col}),MONTH({col})") };
        let both = o.writeoff == 2;
        let hidden: Vec<String> = self.db.select::<Def>("WHERE Category = ? AND ItemValue != ''", (DefCat::PaySplitUnearnedType.0,))?.iter().map(|x| x.def_num.to_string()).collect();
        // Procedures.
        let q = format!(
            "SELECT procedurelog.ProcDate,procedurelog.ClinicNum,SUM(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits))-IFNULL(SUM(cp.WriteOff),0) Production \
            FROM procedurelog LEFT JOIN (SELECT SUM(claimproc.WriteOff) AS WriteOff, claimproc.ProcNum FROM claimproc WHERE claimproc.Status=7 GROUP BY claimproc.ProcNum) cp \
            ON procedurelog.ProcNum=cp.ProcNum WHERE procedurelog.ProcStatus = 2 {}AND procedurelog.ProcDate >= {fd} AND procedurelog.ProcDate <= {td} \
            GROUP BY ClinicNum,{} ORDER BY ClinicNum,ProcDate",
            w("procedurelog"),
            day("procedurelog.ProcDate")
        );
        let prod = Src::load(self, &q, 0, 1, &[2])?;
        // Adjustments (the monthly report adds the scheduled procedures' discounts).
        let q = if by_day {
            format!(
                "SELECT U.AdjDate,U.ClinicNum,SUM(U.Adjustment) Adjustment FROM( SELECT adjustment.AdjDate,adjustment.ClinicNum,adjustment.AdjAmt Adjustment FROM adjustment \
                WHERE AdjDate >= {fd} AND AdjDate <= {td} {}UNION ALL SELECT DATE(appointment.AptDateTime) AdjDate, procedurelog.ClinicNum, \
                -(procedurelog.Discount + procedurelog.DiscountPlanAmt) Adjustment FROM appointment INNER JOIN procedurelog ON appointment.AptNum = procedurelog.AptNum \
                AND procedurelog.ProcStatus=1 WHERE appointment.AptStatus = 1 AND appointment.AptDateTime>={} AND appointment.AptDateTime<={} {}) AS U \
                GROUP BY ClinicNum,YEAR(U.AdjDate),MONTH(U.AdjDate),DAY(U.AdjDate) ORDER BY ClinicNum,AdjDate",
                w("adjustment"),
                sqldt(from, false),
                sqldt(to, true),
                w("procedurelog")
            )
        } else {
            format!(
                "SELECT adjustment.AdjDate,adjustment.ClinicNum,SUM(adjustment.AdjAmt) Adjustment FROM adjustment WHERE adjustment.AdjDate >= {fd} AND adjustment.AdjDate <= {td} \
                {}GROUP BY ClinicNum,YEAR(adjustment.AdjDate),MONTH(adjustment.AdjDate) ORDER BY ClinicNum,AdjDate",
                w("adjustment")
            )
        };
        let adj = Src::load(self, &q, 0, 1, &[2])?;
        // Insurance write-offs.
        let wcp = w("claimproc");
        let wo = match o.writeoff {
            0 => {
                let q = format!(
                    "SELECT claimproc.DateCP Date,claimproc.ClinicNum,SUM(claimproc.WriteOff) WriteOff FROM claimproc WHERE claimproc.DateCP >= {fd} AND claimproc.DateCP <= {td} \
                    {wcp}AND claimproc.Status IN{}(1,4) GROUP BY ClinicNum,{} ORDER BY ClinicNum,DateCP",
                    if by_day { "" } else { " " },
                    day("claimproc.DateCP")
                );
                Src::load(self, &q, 0, 1, &[2])?
            }
            2 => {
                let q = format!(
                    "SELECT claimsnapshot.DateTEntry Date, SUM(IFNULL(NULLIF(claimsnapshot.WriteOff, -1),0)) WriteOffEst, claimproc.ClinicNum, claimproc.ClaimProcNum FROM claimproc \
                    INNER JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum WHERE claimsnapshot.DateTEntry>={} AND claimsnapshot.DateTEntry<={} \
                    AND claimproc.Status IN (1,4,0) {wcp}GROUP BY ClinicNum,{} ORDER BY ClinicNum,Date",
                    sqldt(from, false),
                    sqldt(to, true),
                    day("claimsnapshot.DateTEntry")
                );
                Src::load(self, &q, 0, 2, &[1])?
            }
            _ => {
                let q = format!(
                    "SELECT claimproc.ProcDate Date,claimproc.ClinicNum,SUM(claimproc.WriteOff) WriteOff FROM claimproc WHERE claimproc.ProcDate >= {fd} AND claimproc.ProcDate <= {td} \
                    {wcp}AND claimproc.Status IN (1,4,0) GROUP BY ClinicNum,{} ORDER BY ClinicNum,ProcDate",
                    if by_day { "YEAR(claimproc.ProcDate), MONTH(claimproc.ProcDate),DAY(claimproc.ProcDate)".to_string() } else { "YEAR(claimproc.ProcDate), MONTH(claimproc.ProcDate)".to_string() }
                );
                Src::load(self, &q, 0, 1, &[2])?
            }
        };
        // Scheduled production (monthly only).
        let sched = if by_day {
            let sub_wo = self.db.pref("ReportPandIschedProdSubtractsWO")?.as_deref() == Some("1");
            let est = if sub_wo {
                "SUM(IFNULL(CASE WHEN WriteOffEstOverride != -1 THEN WriteOffEstOverride ELSE WriteOffEst END,0)) WriteoffEstimate "
            } else {
                "SUM(IFNULL((CASE WHEN claimproc.Status=6 THEN 0 WHEN WriteOffEstOverride != -1 THEN WriteOffEstOverride ELSE WriteOffEst END),0)) WriteoffEstimate "
            };
            let q = format!(
                "SELECT DATE(t.AptDateTime) SchedDate,SUM(t.Fee-t.WriteoffEstimate) Amount,ClinicNum FROM (SELECT appointment.AptDateTime,\
                IFNULL(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits),0) Fee,appointment.ClinicNum,{est}FROM appointment \
                LEFT JOIN procedurelog ON appointment.AptNum = procedurelog.AptNum AND procedurelog.ProcStatus=1 LEFT JOIN claimproc ON procedurelog.ProcNum = claimproc.ProcNum \
                AND claimproc.Status IN(6,8)  AND (WriteOffEst != -1 OR WriteOffEstOverride != -1) WHERE appointment.AptStatus = 1 AND appointment.AptDateTime>={} \
                AND appointment.AptDateTime<={} {} GROUP BY procedurelog.ProcNum) t GROUP BY SchedDate,ClinicNum ORDER BY SchedDate",
                sqldt(from, false),
                sqldt(to, true),
                w("procedurelog")
            );
            Src::load(self, &q, 0, 2, &[1])?
        } else {
            Src { rows: vec![] }
        };
        // Patient income.
        let mut wp = if some { format!(" AND paysplit.ProvNum IN ({list}) ") } else { String::new() };
        if !o.unearned {
            wp += " AND paysplit.UnearnedType=0 ";
        }
        if filter_clin {
            wp += &format!(" AND paysplit.ClinicNum IN ({cl}) ");
        }
        let mut q = format!(
            "SELECT paysplit.DatePay,paysplit.ClinicNum,SUM(IF(paysplit.UnearnedType = 0,paysplit.SplitAmt,0)) Income,SUM(IF(paysplit.UnearnedType != 0,paysplit.SplitAmt,0)) UnearnedIncome \
            FROM paysplit WHERE paysplit.IsDiscount=0 {wp}"
        );
        if !hidden.is_empty() {
            q += &format!("AND paysplit.UnearnedType NOT IN ({}) ", hidden.join(","));
        }
        q += &format!("AND paysplit.DatePay >= {fd} AND paysplit.DatePay <= {td} GROUP BY ClinicNum,{} ORDER BY ClinicNum,DatePay", day("paysplit.DatePay"));
        let pay = Src::load(self, &q, 0, 1, &[2, 3])?;
        // Insurance income.
        let q = format!(
            "SELECT claimpayment.CheckDate,claimproc.ClinicNum,SUM(claimproc.InsPayamt) Ins FROM claimpayment,claimproc WHERE claimproc.ClaimPaymentNum = claimpayment.ClaimPaymentNum \
            AND claimpayment.CheckDate >= {fd} AND claimpayment.CheckDate <= {td} {wcp} GROUP BY claimpayment.CheckDate,ClinicNum ORDER BY ClinicNum,CheckDate"
        );
        let ins = Src::load(self, &q, 0, 1, &[2])?;
        // Write-off adjustments ("both").
        let woadj = if both {
            let q = format!(
                "SELECT claimproc.DateCP Date, claimproc.ClinicNum, -SUM(IFNULL(NULLIF(claimsnapshot.WriteOff, -1),0)) WriteOffEst, SUM(claimproc.WriteOff) WriteOff, claimproc.ClaimNum \
                FROM claimproc LEFT JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum WHERE claimproc.DateCP BETWEEN {fd} AND {td} \
                AND claimproc.Status IN (1,4) {wcp}{}GROUP BY ClinicNum,{}",
                if by_day { "" } else { " " },
                if by_day { "YEAR(claimproc.DateCP), MONTH(claimproc.DateCP),DAY(claimproc.DateCP)".to_string() } else { "YEAR(claimproc.DateCP), MONTH(claimproc.DateCP) ".to_string() }
            );
            Src::load(self, &q, 0, 1, &[2, 3])?
        } else {
            Src { rows: vec![] }
        };
        Ok([prod, adj, wo, sched, pay, ins, woadj])
    }

    /// RunMonthly (by_day) and RunAnnual.
    pub(crate) fn prod_inc_monthly_annual(&mut self, o: &ProdIncOpts, from: NaiveDate, to: NaiveDate) -> Result<ReportOutput> {
        let monthly = o.mode == ProdIncMode::Monthly;
        let [prod, adj, wo, sched, pay, ins, woadj] = self.prod_inc_sources(o, from, to, monthly)?;
        let both = o.writeoff == 2;
        let unearned = o.unearned;
        // The periods: every day of the range, or every month from the first.
        let periods: Vec<NaiveDate> = if monthly {
            (0..=(to - from).num_days()).map(|i| from + chrono::Duration::days(i)).collect()
        } else {
            let n = (to.year() - from.year()) * 12 + (to.month() as i32 - from.month() as i32) + 1;
            (0..n.max(0)).map(|i| from.checked_add_months(chrono::Months::new(i as u32)).unwrap()).collect()
        };
        let mut names: Vec<String> = vec!["Month".into()];
        if monthly {
            names.push("Day".into());
        }
        names.push("Production".into());
        if monthly {
            names.push("Sched".into());
        }
        names.push("Adjustments".into());
        if both {
            names.extend(["Writeoff Est".into(), "Writeoff Adj".into()]);
        } else {
            names.push("Writeoff".into());
        }
        names.extend(["Tot Prod".into(), "Pt Income".into()]);
        if unearned {
            names.push("Unearned Pt Income".into());
        }
        names.extend(["Ins Income".into(), "Total Income".into(), "Total Pt Income".into()]);
        // One row per period, over every clinic (the Total table) or one clinic (the Clinic table, with its name before
        // Total Pt Income).
        let make_rows = |clinic: Option<(i64, String)>| -> Vec<Vec<Val>> {
            let mut rows: Vec<Vec<Val>> = vec![];
            let cf = clinic.as_ref().map(|c| c.0);
            for d in &periods {
                let d = *d;
                let same = |x: NaiveDate| if monthly { x == d } else { x.year() == d.year() && x.month() == d.month() };
                let production = prod.sum(same, cf)[0];
                let adjust = adj.sum(same, cf)[0];
                let w = -wo.sum(same, cf)[0];
                let wa = woadj.sum(same, cf);
                let wadj = -(wa[0] + wa[1]);
                let sch = if monthly { sched.sum(|x| x == d, cf)[0] } else { 0.0 };
                let p = pay.sum(same, cf);
                let (pt, un) = (p[0], p[1]);
                let insinc = ins.sum(same, cf)[0];
                let total_prod = if both { production + adjust + w + wadj + sch } else { production + adjust + w + sch };
                let total_pt = pt + un;
                let total_inc = total_pt + insinc;
                let s = |x: f64| Val::Str(n2(x));
                let mut r: Vec<Val> = vec![];
                if monthly {
                    r.push(Val::Str(crate::format::short_date_raw(d)));
                    r.push(Val::Str(d.format("%a").to_string()));
                } else {
                    r.push(Val::Str(d.format("%b %Y").to_string()));
                }
                r.push(s(production));
                if monthly {
                    r.push(s(sch));
                }
                r.push(s(adjust));
                if both {
                    r.push(s(w));
                    r.push(s(wadj));
                } else {
                    r.push(s(w));
                }
                r.push(s(total_prod));
                r.push(s(pt));
                if unearned {
                    r.push(s(un));
                }
                r.push(s(insinc));
                r.push(s(total_inc));
                if let Some((_, name)) = &clinic {
                    r.push(Val::Str(name.clone()));
                    r.push(s(total_pt));
                } else {
                    // The annual report keeps this one unformatted (decimal.ToString()).
                    r.push(if monthly { s(total_pt) } else { Val::Str(dec_text(total_pt)) });
                }
                rows.push(r);
            }
            rows
        };
        let rows = make_rows(None);
        // The Clinic table: each report clinic's rows, named by its Description (" (hidden)" added; "Unassigned" has
        // none and shows blank).
        let list_clinics = o.clinics.report_clinics(&mut self.db, &self.user)?;
        let mut clinic_rows: Vec<Vec<Val>> = vec![];
        for c in &list_clinics {
            let name = if c.clinic_num == 0 {
                String::new()
            } else {
                let mut d = c.description.clone();
                if c.is_hidden {
                    d += " (hidden)";
                }
                if d.is_empty() { "Unassigned".into() } else { d }
            };
            clinic_rows.extend(make_rows(Some((c.clinic_num, name))));
        }
        let mut clinic_names = names.clone();
        clinic_names.insert(clinic_names.len() - 1, "Clinic".into());
        // The columns.
        let mut cols = vec![];
        if monthly {
            cols.push(qc("Date", 70.0, Kind::Str));
            cols.push(qc("Day", 35.0, Kind::Str));
            cols.push(qc("Production", 90.0, Kind::Num));
            cols.push(qc("Sched", 85.0, Kind::Num));
            cols.push(qc("Adj", 85.0, Kind::Num));
        } else {
            cols.push(qc("Month", 65.0, Kind::Str));
            cols.push(qc("Production", 110.0, Kind::Num));
            cols.push(qc("Adjustments", 110.0, Kind::Num));
        }
        let (wew, waw, ww, tpw, piw, uw, iw, tiw) = if monthly { (95.0, 70.0, 80.0, 90.0, 85.0, 80.0, 85.0, 90.0) } else { (115.0, 80.0, 110.0, 110.0, 100.0, 80.0, 100.0, 110.0) };
        if both {
            cols.push(qc("Write-off Est", wew, Kind::Num));
            cols.push(qc("Write-off Adj", waw, Kind::Num));
        } else {
            cols.push(qc("Write-off", ww, Kind::Num));
        }
        cols.push(qc("Tot Prod", tpw, Kind::Num));
        cols.push(qc("Pt Income", piw, Kind::Num));
        if unearned {
            cols.push(qc("Unearned Pt Income", uw, Kind::Num));
        }
        cols.push(qc("Ins Income", iw, Kind::Num));
        cols.push(qc(if monthly { "Tot Income" } else { "Total Income" }, tiw, Kind::Num));
        let prod_label = match (monthly, both) {
            (true, true) => "Total Production (Production + Scheduled + Adjustments - Write-off Ests - Write-off Adjs): ",
            (true, false) => "Total Production (Production + Scheduled + Adjustments - Write-offs): ",
            (false, true) => "Total Production (Production + Adjustments - Write-off Ests - Write-off Adjs): ",
            (false, false) => "Total Production (Production + Adjustments - Write-offs): ",
        };
        let mut summaries = vec![(prod_label.to_string(), "Tot Prod".to_string(), vec![1], String::new())];
        if unearned {
            summaries.push(("Total Pt Income (Pt Income + Unearned Pt Income): ".into(), "Total Pt Income".into(), vec![1], String::new()));
        }
        summaries.push(("Total Income (Total Pt Income + Ins Income): ".into(), "Total Income".into(), vec![1], String::new()));
        let breakdown = o.clinics.enabled && o.clinic_breakdown;
        let mut queries = vec![];
        if breakdown && o.clinics.rows().len() > 1 {
            // A table per clinic, then the totals of all of them with the summaries.
            queries.push(Query { title: String::new(), names: clinic_names, rows: clinic_rows, cols: cols.clone(), group: 1, split: Some(("Clinic".into(), crate::report_daily::Split::Value)), summaries: vec![], negative_summary: false, style: None });
            let summaries = summaries.into_iter().map(|(a, b, _, d)| (a, b, vec![2], d)).collect();
            queries.push(Query { title: "Totals".into(), names, rows, cols, group: 2, split: None, summaries, negative_summary: false, style: None });
        } else if breakdown {
            queries.push(Query { title: String::new(), names: clinic_names, rows: clinic_rows, cols, group: 1, split: Some(("Clinic".into(), crate::report_daily::Split::Value)), summaries, negative_summary: false, style: None });
        } else {
            queries.push(Query { title: String::new(), names, rows, cols, group: 1, split: None, summaries, negative_summary: false, style: None });
        }
        let provs_sub = if o.all_provs { "All Providers".to_string() } else { o.prov_sel.iter().map(|i| o.provs[*i].abbr.clone()).collect::<Vec<_>>().join(", ") };
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let title = if monthly { "Monthly Production and Income" } else { "Annual Production and Income" };
        let date_range = format!("{} - {}", crate::format::short_date_raw(from), crate::format::short_date_raw(to));
        let mut subtitles = vec![practice, date_range, provs_sub];
        if o.clinics.enabled {
            subtitles.push(o.clinics.subtitle("All Clinics (includes hidden)"));
        }
        // Columns in Tahoma 8 (Monthly) or 9 (Annual); the summaries in Tahoma 9 bold, 75 right, under Write-off (Monthly
        // without the estimates) or Tot Prod, the production 30 down and the incomes 4.
        let align = if monthly && !both { "Write-off" } else { "Tot Prod" };
        for q in &mut queries {
            let mut st = crate::report_daily::QStyle::default().cols(if monthly { 8.0 } else { 9.0 }, false);
            for (k, _) in q.summaries.iter().enumerate() {
                st = st.sum_at(align, 75, if k == 0 { 30 } else { 4 });
            }
            q.style = Some(st);
        }
        let print = crate::report_daily::PrintOpts {
            name: if monthly { "MonthlyP&I" } else { "AnnualP&I" }.into(),
            sub_names: ["PracName", "Date", "Providers", "Clinics"].iter().map(|x| x.to_string()).collect(),
            landscape: both || unearned,
            ..Default::default()
        };
        Ok(Layout { title: title.into(), subtitles, queries, print }.render())
    }
}

impl Session {
    /// RunProvider with GetProviderDataForClinics (clinics off): one row per provider that has any data, in the
    /// provider list's order ("No Provider" first when all providers are chosen).
    pub(crate) fn prod_inc_provider(&mut self, o: &ProdIncOpts, from: NaiveDate, to: NaiveDate) -> Result<ReportOutput> {
        let (prod, adj, wo, pay, ins, woadj) = self.prod_inc_daily_tables(o, from, to)?;
        let both = o.writeoff == 2;
        let unearned = o.unearned;
        let provs: Vec<Provider> = if o.all_provs { o.provs_all.clone() } else { o.prov_sel.iter().map(|i| o.provs[*i].clone()).collect() };
        let pn = |v: &Val| cell_f64(v) as i64;
        let cn = |v: &Val| crate::report_daily::cell_text(v).parse::<i64>().unwrap_or(0);
        // (rows, provider column, clinic column, amount columns) for each source.
        let wo_cols: (usize, usize, Vec<usize>) = if both { (7, 5, vec![2]) } else { (8, 4, vec![5]) };
        let sum = |rows: &Vec<Vec<Val>>, pcol: usize, ccol: usize, cols: &[usize], prov: i64, clinic: Option<i64>| -> Option<Vec<f64>> {
            let mut found = false;
            let mut v = vec![0.0; cols.len()];
            for r in rows.iter().filter(|r| pn(&r[pcol]) == prov && clinic.is_none_or(|c| cn(&r[ccol]) == c)) {
                found = true;
                for (k, c) in cols.iter().enumerate() {
                    v[k] += cell_f64(&r[*c]);
                }
            }
            found.then_some(v)
        };
        let mut names: Vec<String> = vec!["Provider".into(), "Production".into(), "Adjustments".into()];
        if both {
            names.extend(["Writeoff Est".into(), "Writeoff Adj".into()]);
        } else {
            names.push("Writeoff".into());
        }
        names.extend(["Tot Prod".into(), "Pt Income".into()]);
        if unearned {
            names.push("Unearned Pt Income".into());
        }
        names.extend(["Ins Income".into(), "Total Income".into(), "Total Pt Income".into()]);
        // One row per provider with any data, over every clinic or one clinic (then its name before Total Pt Income).
        let make_rows = |clinic: Option<(i64, String)>| -> Vec<Vec<Val>> {
            let cf = clinic.as_ref().map(|c| c.0);
            let mut rows: Vec<Vec<Val>> = vec![];
            for p in &provs {
                let mut has = false;
                let mut take = |x: Option<Vec<f64>>, n: usize| -> Vec<f64> {
                    match x {
                        Some(v) => {
                            has = true;
                            v
                        }
                        None => vec![0.0; n],
                    }
                };
                let production = take(sum(&prod, 7, 4, &[5], p.prov_num, cf), 1)[0];
                let adjust = take(sum(&adj, 7, 4, &[5], p.prov_num, cf), 1)[0];
                let w = take(sum(&wo, wo_cols.0, wo_cols.1, &wo_cols.2, p.prov_num, cf), 1)[0];
                let wa = take(sum(&woadj, 9, 4, &[5, 6], p.prov_num, cf), 2);
                let wadj = wa[0] + wa[1];
                let pt = take(sum(&pay, 8, 4, &[5, 6], p.prov_num, cf), 2);
                let insinc = take(sum(&ins, 7, 4, &[5], p.prov_num, cf), 1)[0];
                if !has {
                    continue;
                }
                let total_prod = if both { production + adjust + w + wadj } else { production + adjust + w };
                let total_pt = pt[0] + pt[1];
                let total_inc = total_pt + insinc;
                let s = |x: f64| Val::Str(n2(x));
                let mut r = vec![Val::Str(p.abbr.clone()), s(production), s(adjust), s(w)];
                if both {
                    r.push(s(wadj));
                }
                r.extend([s(total_prod), s(pt[0])]);
                if unearned {
                    r.push(s(pt[1]));
                }
                r.extend([s(insinc), s(total_inc)]);
                if let Some((_, name)) = &clinic {
                    r.push(Val::Str(name.clone()));
                }
                r.push(s(total_pt));
                rows.push(r);
            }
            rows
        };
        let rows = make_rows(None);
        // GetProviderDataForClinics' Clinic table: the clinic's Description ("Unassigned" has none and shows blank).
        let list_clinics = o.clinics.report_clinics(&mut self.db, &self.user)?;
        let mut clinic_rows: Vec<Vec<Val>> = vec![];
        for c in &list_clinics {
            let name = if c.clinic_num == 0 {
                String::new()
            } else if c.description.is_empty() {
                "Unassigned".into()
            } else {
                c.description.clone()
            };
            clinic_rows.extend(make_rows(Some((c.clinic_num, name))));
        }
        let mut clinic_names = names.clone();
        clinic_names.insert(clinic_names.len() - 1, "Clinic".into());
        let mut cols = vec![qc("Provider", 110.0, Kind::Str), qc("Production", 90.0, Kind::Num), qc("Adjustments", 90.0, Kind::Num)];
        if both {
            cols.push(qc("Write-off Est", 90.0, Kind::Num));
            cols.push(qc("Write-off Adj", 90.0, Kind::Num));
        } else {
            cols.push(qc("Write-off", 90.0, Kind::Num));
        }
        cols.push(qc("Tot Prod", 90.0, Kind::Num));
        cols.push(qc("Pt Income", 90.0, Kind::Num));
        if unearned {
            cols.push(qc("Unearned Pt Income", 90.0, Kind::Num));
        }
        cols.push(qc("Ins Income", 90.0, Kind::Num));
        cols.push(qc("Total Income", 90.0, Kind::Num));
        let breakdown = o.clinics.enabled && o.clinic_breakdown;
        let split = Some(("Clinic".to_string(), crate::report_daily::Split::Value));
        let mut queries = vec![];
        if breakdown {
            queries.push(Query { title: String::new(), names: clinic_names, rows: clinic_rows, cols: cols.clone(), group: 1, split, summaries: vec![], negative_summary: false, style: None });
            if o.clinics.rows().len() > 1 {
                queries.push(Query { title: "Totals".into(), names, rows, cols, group: 2, split: None, summaries: vec![], negative_summary: false, style: None });
            }
        } else {
            queries.push(Query { title: String::new(), names, rows, cols, group: 1, split: None, summaries: vec![], negative_summary: false, style: None });
        }
        let provs_sub = if o.all_provs { "All Providers".to_string() } else { o.prov_sel.iter().map(|i| o.provs[*i].abbr.clone()).collect::<Vec<_>>().join(", ") };
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        let date_range = format!("{} - {}", crate::format::short_date_raw(from), crate::format::short_date_raw(to));
        let mut subtitles = vec![practice, date_range, provs_sub];
        if o.clinics.enabled {
            subtitles.push(o.clinics.subtitle("All Clinics (includes hidden)"));
        }
        let print = crate::report_daily::PrintOpts {
            name: "Provider P&I".into(),
            sub_names: ["PracName", "Date", "Providers", "Clinics"].iter().map(|x| x.to_string()).collect(),
            landscape: both || unearned,
            ..Default::default()
        };
        Ok(Layout { title: "Provider Production and Income".into(), subtitles, queries, print }.render())
    }
}

impl Session {
    /// The radio buttons (SetDates): picking a report sets the dates to today, this month or this year.
    pub fn prod_inc_set_mode(&self, o: &mut ProdIncOpts, mode: ProdIncMode) {
        o.mode = mode;
        // The daily report unchecks the breakdown while clinic info is unchecked.
        if mode == ProdIncMode::Daily && o.clinics.enabled && !o.clinic_info {
            o.clinic_breakdown = false;
        }
        let today = self.today();
        let (from, to) = match mode {
            ProdIncMode::Daily | ProdIncMode::Provider => (today, today),
            ProdIncMode::Monthly => {
                let f = today.with_day(1).unwrap();
                (f, f.checked_add_months(chrono::Months::new(1)).unwrap() - chrono::Duration::days(1))
            }
            ProdIncMode::Annual => (NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap(), NaiveDate::from_ymd_opt(today.year(), 12, 31).unwrap()),
        };
        o.from = crate::format::short_date_raw(from);
        o.to = crate::format::short_date_raw(to);
    }
}
