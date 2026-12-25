//! Production and Income (FormRpProdInc and RpProdInc): the daily report, with the write-offs by insurance payment
//! date, procedure date, or claim payment date with snapshots ("both").
use super::{cell_date, cell_f64, cell_text, money, qc, text_rows, Kind, Layout, Query, Split};
use crate::format::{parse_short_date, short_date_raw};
use crate::report::ReportOutput;
use crate::{fail, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, NaiveDate};

/// Which report the window runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProdIncMode {
    Daily,
    Monthly,
    Annual,
    Provider,
}

/// The Production and Income window.
#[derive(Clone, Debug)]
pub struct ProdIncOpts {
    pub mode: ProdIncMode,
    pub from: String,
    pub to: String,
    pub all_provs: bool,
    /// The providers in the list (not hidden on reports), "No Provider" first.
    pub provs: Vec<Provider>,
    /// Every provider not deleted, "No Provider" first (what All means).
    pub provs_all: Vec<Provider>,
    pub prov_sel: Vec<usize>,
    /// 0 insurance payment date, 1 procedure date, 2 claim payment date ("both").
    pub writeoff: u8,
    pub unearned: bool,
}

fn sqld(d: NaiveDate) -> String {
    d.format("'%Y-%m-%d'").to_string()
}

impl Session {
    /// FormRpProdInc_Load (without preset dates): the providers and the default write-off choice.
    pub fn prod_inc_open(&mut self, mode: ProdIncMode) -> Result<ProdIncOpts> {
        let mut provs_all = self.db.select::<Provider>("WHERE ProvStatus != 2 ORDER BY ItemOrder", ())?;
        provs_all.insert(0, Provider { prov_num: 0, abbr: "No Provider".into(), ..Default::default() });
        let all_allowed = self.has_permission(EnumPermType::ReportProdIncAllProviders)?;
        if !all_allowed {
            let me = self.db.select_one::<Provider>(self.user.prov_num)?;
            if let Some(p) = me {
                provs_all.retain(|x| x.f_name == p.f_name && x.l_name == p.l_name);
            }
        }
        let provs: Vec<Provider> = provs_all.iter().filter(|p| !p.is_hidden_report).cloned().collect();
        let writeoff = match self.db.pref("ReportsPPOwriteoffDefaultToProcDate")?.as_deref() {
            Some("0") => 0,
            Some("1") => 1,
            _ => 2,
        };
        let today = self.today();
        let (from, to) = match mode {
            ProdIncMode::Daily | ProdIncMode::Provider => (today, today),
            ProdIncMode::Monthly => {
                let f = today.with_day(1).unwrap();
                let t = f.checked_add_months(chrono::Months::new(1)).unwrap() - chrono::Duration::days(1);
                (f, t)
            }
            ProdIncMode::Annual => (NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap(), NaiveDate::from_ymd_opt(today.year(), 12, 31).unwrap()),
        };
        let mut o = ProdIncOpts {
            mode,
            from: short_date_raw(from),
            to: short_date_raw(to),
            all_provs: all_allowed,
            prov_sel: vec![],
            provs,
            provs_all,
            writeoff,
            unearned: true,
        };
        if !all_allowed {
            o.prov_sel = (0..o.provs.len()).collect();
        }
        Ok(o)
    }

    /// The dates OpenReportHelper presets for Today, Yesterday, This Month, Last Month and This Year.
    pub fn prod_inc_preset(&mut self, name: &str) -> Result<ProdIncOpts> {
        let today = self.today();
        let (mode, from, to) = match name {
            "ODToday" => (ProdIncMode::Daily, today, today),
            "ODYesterday" => {
                let d = if today.weekday() == chrono::Weekday::Mon { today - chrono::Duration::days(3) } else { today - chrono::Duration::days(1) };
                (ProdIncMode::Daily, d, d)
            }
            "ODThisMonth" => {
                let f = today.with_day(1).unwrap();
                (ProdIncMode::Monthly, f, f.checked_add_months(chrono::Months::new(1)).unwrap() - chrono::Duration::days(1))
            }
            "ODLastMonth" => {
                let this = today.with_day(1).unwrap();
                (ProdIncMode::Monthly, this.checked_sub_months(chrono::Months::new(1)).unwrap(), this - chrono::Duration::days(1))
            }
            _ => (ProdIncMode::Annual, NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap(), NaiveDate::from_ymd_opt(today.year(), 12, 31).unwrap()),
        };
        let mut o = self.prod_inc_open(mode)?;
        o.from = short_date_raw(from);
        o.to = short_date_raw(to);
        Ok(o)
    }

    /// The security log text for how the report was opened.
    pub fn prod_inc_log(&mut self, name: &str) -> Result<()> {
        let text = match name {
            "ODToday" => "Production and Income report run for today.",
            "ODYesterday" => "Production and Income report run for yesterday.",
            "ODThisMonth" => "Production and Income report run for this month.",
            "ODLastMonth" => "Production and Income report run for last month.",
            "ODThisYear" => "Production and Income report run for this year.",
            _ => "Production and Income report 'more options' accessed.",
        };
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, EnumPermType::Reports, 0, text, 0)
    }

    /// Run (butOK_Click): the daily, monthly and annual reports (report_more has the monthly and annual).
    pub fn prod_inc_run(&mut self, o: &ProdIncOpts) -> Result<ReportOutput> {
        let from = parse_short_date(&o.from).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
        let to = parse_short_date(&o.to).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?;
        if !o.all_provs && o.prov_sel.is_empty() {
            return fail("At least one provider must be selected.");
        }
        if to < from {
            return fail("To date cannot be before From date.");
        }
        match o.mode {
            ProdIncMode::Daily => self.prod_inc_daily(o, from, to),
            ProdIncMode::Monthly | ProdIncMode::Annual => self.prod_inc_monthly_annual(o, from, to),
            ProdIncMode::Provider => self.prod_inc_provider(o, from, to),
        }
    }

    /// RunDaily with RpProdInc.GetDailyData and GetDailyProdIncDataSet (clinics off).
    /// GetDailyProdIncDataSet (clinics off): procedures, adjustments, write-offs, patient income, insurance income and
    /// (for "both") the write-off adjustments, as the queries return them.
    #[allow(clippy::type_complexity)]
    pub(crate) fn prod_inc_daily_tables(
        &mut self,
        o: &ProdIncOpts,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<(Vec<Vec<Val>>, Vec<Vec<Val>>, Vec<Vec<Val>>, Vec<Vec<Val>>, Vec<Vec<Val>>, Vec<Vec<Val>>)> {
        let provs: Vec<i64> = if o.all_provs { o.provs_all.iter().map(|p| p.prov_num).collect() } else { o.prov_sel.iter().map(|i| o.provs[*i].prov_num).collect() };
        let list = provs.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let has_all = o.all_provs;
        let (fd, td) = (sqld(from), sqld(to));
        let where_prov = if !has_all && !provs.is_empty() { format!("AND provider.ProvNum IN ({list}) ") } else { String::new() };
        let name = "CONCAT(CONCAT(CONCAT(CONCAT(patient.LName, ', '),patient.FName),' '),patient.MiddleI) namelf";
        let name2 = "CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),patient.FName),' '),patient.MiddleI) namelf";
        // Procedures.
        let q_prod = format!(
            "SELECT procedurelog.ProcDate Date, {name}, procedurecode.Descript Description, provider.Abbr, procedurelog.ClinicNum Clinic, \
            procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)-IFNULL(SUM(claimproc.WriteOff),0) Production, procedurelog.ProcNum, provider.ProvNum \
            FROM patient INNER JOIN procedurelog ON patient.PatNum=procedurelog.PatNum AND procedurelog.ProcStatus='2' AND procedurelog.ProcDate >= {fd} AND procedurelog.ProcDate <= {td}  \
            INNER JOIN provider ON procedurelog.ProvNum=provider.ProvNum {where_prov}INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum \
            LEFT JOIN claimproc ON procedurelog.ProcNum=claimproc.ProcNum AND claimproc.Status='7' GROUP BY procedurelog.ProcNum ORDER BY Date,namelf"
        );
        let prod = text_rows(&mut self.db, &q_prod)?;
        // Adjustments.
        let q_adj = format!(
            "SELECT adjustment.AdjDate Date, {name}, definition.ItemName Description, provider.Abbr, adjustment.ClinicNum Clinic, adjustment.AdjAmt AdjAmt, adjustment.AdjNum, provider.ProvNum \
            FROM adjustment INNER JOIN patient ON adjustment.PatNum=patient.PatNum INNER JOIN definition ON adjustment.AdjType=definition.DefNum \
            INNER JOIN provider ON adjustment.ProvNum=provider.ProvNum {where_prov}WHERE adjustment.AdjDate >= {fd} AND adjustment.AdjDate <= {td}  ORDER BY Date,namelf"
        );
        let adj = text_rows(&mut self.db, &q_adj)?;
        // Insurance write-offs.
        let w_cp = if !has_all && !provs.is_empty() { format!("AND claimproc.ProvNum IN ({list}) ") } else { String::new() };
        let joins = "FROM claimproc LEFT JOIN patient ON claimproc.PatNum = patient.PatNum LEFT JOIN provider ON provider.ProvNum = claimproc.ProvNum \
            LEFT JOIN insplan ON insplan.PlanNum = claimproc.PlanNum LEFT JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum \
            LEFT JOIN procedurelog ON procedurelog.ProcNum=claimproc.ProcNum LEFT JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum ";
        let q_wo = match o.writeoff {
            0 => format!(
                "SELECT claimproc.DateCP Date, {name2}, CONCAT(CONCAT(procedurecode.AbbrDesc,' '),carrier.CarrierName) Description, provider.Abbr, claimproc.ClinicNum Clinic, \
                -SUM(claimproc.WriteOff) WriteOff, claimproc.ClaimNum, claimproc.ClaimProcNum, provider.ProvNum {joins}WHERE claimproc.Status IN (1,4) {w_cp}\
                AND (claimproc.WriteOff > '.0001' OR claimproc.WriteOff < -.0001)  AND claimproc.DateCP >= {fd} AND claimproc.DateCP <= {td} GROUP BY claimproc.ClaimProcNum ORDER BY Date,namelf"
            ),
            1 => format!(
                "SELECT claimproc.ProcDate Date,CONCAT(CONCAT(CONCAT(CONCAT(patient.LName,', '),patient.FName),' '),patient.MiddleI) namelf,CONCAT(CONCAT(procedurecode.AbbrDesc,' '),carrier.CarrierName) Description,\
                provider.Abbr,claimproc.ClinicNum Clinic,-SUM(claimproc.WriteOff) WriteOff,claimproc.ClaimNum, claimproc.ClaimProcNum, provider.ProvNum {joins}WHERE claimproc.Status IN (1,4,0) {w_cp}\
                AND (claimproc.WriteOff > '.0001' OR claimproc.WriteOff < -.0001) AND claimproc.ProcDate >= {fd} AND claimproc.ProcDate <= {td} GROUP BY claimproc.ClaimProcNum ORDER BY Date,namelf"
            ),
            _ => {
                let wp = if !has_all && !provs.is_empty() { format!("AND procedurelog.ProvNum IN ({list}) ") } else { String::new() };
                format!(
                    "SELECT provider.Abbr, claimsnapshot.DateTEntry Date, -(IFNULL(NULLIF(claimsnapshot.WriteOff, -1),0)) WriteOffEst, {name2}, \
                    CONCAT(CONCAT(procedurecode.AbbrDesc,' '),COALESCE(carrier.CarrierName,'')) Description, procedurelog.ClinicNum Clinic, claimproc.ClaimProcNum, provider.ProvNum \
                    FROM procedurelog INNER JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum INNER JOIN claimproc ON claimproc.ProcNum=procedurelog.ProcNum \
                    INNER JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum INNER JOIN provider ON claimproc.ProvNum=provider.ProvNum \
                    INNER JOIN patient ON patient.PatNum=procedurelog.PatNum LEFT JOIN insplan ON insplan.PlanNum = claimproc.PlanNum LEFT JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum \
                    WHERE claimsnapshot.DateTEntry>={} AND claimsnapshot.DateTEntry<={} AND claimproc.Status IN (1,4,0) {wp}GROUP BY claimproc.ClaimProcNum ORDER BY Date,namelf",
                    from.format("'%Y-%m-%d 00:00:00'"),
                    to.format("'%Y-%m-%d 23:59:59'")
                )
            }
        };
        let wo = text_rows(&mut self.db, &q_wo)?;
        // Patient income.
        let hidden: Vec<String> = self.db.select::<Def>("WHERE Category = ? AND ItemValue != ''", (DefCat::PaySplitUnearnedType.0,))?.iter().map(|x| x.def_num.to_string()).collect();
        let mut w_pay = String::new();
        if !has_all && !provs.is_empty() {
            w_pay = format!(" AND paysplit.ProvNum IN ({list}) ");
        }
        if !o.unearned {
            w_pay += " AND paysplit.UnearnedType=0 ";
        }
        let mut q_pay = format!(
            "SELECT paysplit.DatePay Date, {name2}, definition.ItemName Description, IFNULL(provider.Abbr,'Unearned') Abbr, paysplit.ClinicNum Clinic, \
            SUM(IF(paysplit.UnearnedType = 0,paysplit.SplitAmt,0)) PayAmt, SUM(IF(paysplit.UnearnedType != 0,paysplit.SplitAmt,0)) UnearnedIncome, payment.PayNum, provider.ProvNum \
            FROM paysplit LEFT JOIN payment ON payment.PayNum=paysplit.PayNum LEFT JOIN patient ON patient.PatNum=paysplit.PatNum LEFT JOIN provider ON provider.ProvNum=paysplit.ProvNum \
            LEFT JOIN definition ON payment.PayType=definition.DefNum WHERE payment.PayDate >= {fd} AND payment.PayDate <= {td} "
        );
        if !hidden.is_empty() {
            q_pay += &format!("AND paysplit.UnearnedType NOT IN ({}) ", hidden.join(","));
        }
        q_pay += &format!("{w_pay}GROUP BY paysplit.PatNum,paysplit.ProvNum,paysplit.ClinicNum,PayType,paysplit.DatePay ORDER BY Date,namelf");
        let pay = text_rows(&mut self.db, &q_pay)?;
        // Insurance income.
        let q_ins = format!(
            "SELECT claimpayment.CheckDate Date, {name2}, carrier.CarrierName Description, provider.Abbr, claimproc.ClinicNum Clinic, SUM(claimproc.InsPayAmt) InsPayAmt, claimproc.ClaimNum, provider.ProvNum \
            FROM claimproc INNER JOIN patient ON claimproc.PatNum=patient.PatNum INNER JOIN insplan ON claimproc.PlanNum=insplan.PlanNum INNER JOIN carrier ON insplan.CarrierNum=carrier.CarrierNum \
            INNER JOIN provider ON claimproc.ProvNum=provider.ProvNum {where_prov} INNER JOIN claimpayment ON claimproc.ClaimPaymentNum=claimpayment.ClaimPaymentNum \
            WHERE (claimproc.Status=1 OR claimproc.Status=4) AND claimpayment.CheckDate >= {fd} AND claimpayment.CheckDate <= {td}  \
            GROUP BY claimproc.PatNum,claimproc.ProvNum,claimproc.PlanNum,claimproc.ClinicNum,claimpayment.CheckDate ORDER BY Date,namelf"
        );
        let ins = text_rows(&mut self.db, &q_ins)?;
        // Write-off adjustments ("both").
        let mut woadj = vec![];
        if o.writeoff == 2 {
            let q = format!(
                "SELECT claimproc.DateCP Date, {name2}, CONCAT(COALESCE(CONCAT(procedurecode.AbbrDesc,' '),''),COALESCE(carrier.CarrierName,'')) Description, provider.Abbr, \
                claimproc.ClinicNum Clinic, SUM(IFNULL(NULLIF(claimsnapshot.WriteOff, -1),0)) WriteOffEst, -SUM(claimproc.WriteOff) WriteOff, claimproc.ClaimNum, claimproc.ClaimProcNum, provider.ProvNum \
                FROM claimproc LEFT JOIN claimsnapshot ON claimsnapshot.ClaimProcNum=claimproc.ClaimProcNum LEFT JOIN patient ON claimproc.PatNum = patient.PatNum \
                LEFT JOIN provider ON provider.ProvNum = claimproc.ProvNum LEFT JOIN insplan ON insplan.PlanNum = claimproc.PlanNum LEFT JOIN carrier ON carrier.CarrierNum = insplan.CarrierNum \
                LEFT JOIN procedurelog ON procedurelog.ProcNum=claimproc.ProcNum LEFT JOIN procedurecode ON procedurelog.CodeNum=procedurecode.CodeNum \
                WHERE claimproc.DateCP BETWEEN {fd} AND {td} AND claimproc.Status IN (1,4) {w_cp}GROUP BY claimproc.ClaimProcNum ORDER BY Date,namelf"
            );
            woadj = text_rows(&mut self.db, &q)?;
        }
        Ok((prod, adj, wo, pay, ins, woadj))
    }

    fn prod_inc_daily(&mut self, o: &ProdIncOpts, from: NaiveDate, to: NaiveDate) -> Result<ReportOutput> {
        let (prod, adj, wo, pay, ins, woadj) = self.prod_inc_daily_tables(o, from, to)?;
        // GetDailyData: one table, each source in its columns (Date, Name, Description, Provider, Production, Adjust,
        // Write-off(s), Pt Income, Ins Income, ClinicSplit), then sorted.
        let both = o.writeoff == 2;
        let s = |v: &Val| cell_text(v);
        let d = |v: &Val| cell_date(v).map(short_date_raw).unwrap_or_default();
        let zero = || Val::Str("0".into());
        let mut rows: Vec<Vec<Val>> = vec![];
        let mk = |date: String, name: String, desc: String, prov: String, vals: Vec<Val>| -> Vec<Val> {
            let mut r = vec![Val::Str(date), Val::Str(name), Val::Str(desc), Val::Str(prov)];
            r.extend(vals);
            r.push(Val::Str(String::new()));
            r
        };
        let wcols = |est: Val, adj: Val, plain: Val| if both { vec![est, adj] } else { vec![plain] };
        for r in &prod {
            let mut v = vec![Val::Str(s(&r[5])), zero()];
            v.extend(wcols(zero(), zero(), zero()));
            v.extend([zero(), zero()]);
            rows.push(mk(d(&r[0]), s(&r[1]), s(&r[2]), s(&r[3]), v));
        }
        for r in &adj {
            let mut v = vec![zero(), Val::Str(s(&r[5]))];
            v.extend(wcols(zero(), zero(), zero()));
            v.extend([zero(), zero()]);
            rows.push(mk(d(&r[0]), s(&r[1]), s(&r[2]), s(&r[3]), v));
        }
        for r in &wo {
            // Columns differ for "both": Abbr, Date, WriteOffEst, namelf, Description.
            let (date, name, desc, prov, amt) = if both { (d(&r[1]), s(&r[3]), s(&r[4]), s(&r[0]), s(&r[2])) } else { (d(&r[0]), s(&r[1]), s(&r[2]), s(&r[3]), s(&r[5])) };
            let mut v = vec![zero(), zero()];
            v.extend(wcols(Val::Str(amt.clone()), zero(), Val::Str(amt)));
            v.extend([zero(), zero()]);
            rows.push(mk(date, name, desc, prov, v));
        }
        for r in &woadj {
            let adjust = cell_f64(&r[5]) + cell_f64(&r[6]);
            if (adjust - 0.0).abs() <= 0.0000001 {
                continue;
            }
            let mut v = vec![zero(), zero(), zero(), Val::Str(super::dotnet_double(adjust)), zero(), zero()];
            let _ = &mut v;
            rows.push(mk(d(&r[0]), s(&r[1]), s(&r[2]), s(&r[3]), v));
        }
        for r in &pay {
            let amt = decimal_text(cell_f64(&r[6]) + cell_f64(&r[5]), &[s(&r[6]), s(&r[5])]);
            let mut v = vec![zero(), zero()];
            v.extend(wcols(zero(), zero(), zero()));
            v.extend([Val::Str(amt), zero()]);
            rows.push(mk(d(&r[0]), s(&r[1]), s(&r[2]), s(&r[3]), v));
        }
        for r in &ins {
            let mut v = vec![zero(), zero()];
            v.extend(wcols(zero(), zero(), zero()));
            v.extend([zero(), Val::Str(s(&r[5]))]);
            rows.push(mk(d(&r[0]), s(&r[1]), s(&r[2]), s(&r[3]), v));
        }
        // RowComparer: date, then name, then provider (List.Sort).
        crate::dotnet_sort::sort_by(&mut rows, |x, y| {
            let (xd, yd) = (parse_short_date(&s(&x[0])), parse_short_date(&s(&y[0])));
            if xd != yd {
                return xd.cmp(&yd);
            }
            let (xn, yn) = (s(&x[1]), s(&y[1]));
            if xn != yn {
                return crate::format::compare_codes(&xn, &yn);
            }
            let (xp, yp) = (s(&x[3]), s(&y[3]));
            if xp != yp {
                return crate::format::compare_codes(&xp, &yp);
            }
            std::cmp::Ordering::Equal
        });
        // The report.
        let mut names: Vec<String> = ["Date", "Name", "Description", "Provider", "Production", "Adjust"].iter().map(|x| x.to_string()).collect();
        let landscape = both;
        let (dw, nw, desw, pw, prw, aw, ww, ew, adw, piw, iiw) =
            if landscape { (75.0, 130.0, 220.0, 65.0, 75.0, 75.0, 75.0, 75.0, 75.0, 75.0, 75.0) } else { (68.0, 120.0, 180.0, 55.0, 75.0, 70.0, 70.0, 75.0, 75.0, 75.0, 75.0) };
        let mut cols = vec![qc("Date", dw, Kind::Str), qc("Patient Name", nw, Kind::Str), qc("Description", desw, Kind::Str), qc("Prov", pw, Kind::Str), qc("Production", prw, Kind::Num), qc("Adjust", aw, Kind::Num)];
        if both {
            names.extend(["Writeoff Est".into(), "Writeoff Adj".into()]);
            cols.push(qc("Write-off Est", ew, Kind::Num));
            cols.push(qc("Write-off Adj", adw, Kind::Num));
        } else {
            names.push("Writeoff".into());
            cols.push(qc("Write-off", ww, Kind::Num));
        }
        names.extend(["Pt Income".into(), "Ins Income".into(), "ClinicSplit".into()]);
        cols.push(qc("Pt Income", piw, Kind::Num));
        cols.push(qc("Ins Income", iiw, Kind::Num));
        let today = short_date_raw(self.today());
        let mut total_prod = 0.0;
        let mut total_inc = 0.0;
        let base = 4;
        for r in &rows {
            total_prod += cell_f64(&r[base]) + cell_f64(&r[base + 1]);
            if both {
                total_prod += cell_f64(&r[base + 2]) + cell_f64(&r[base + 3]);
                total_inc += cell_f64(&r[base + 4]) + cell_f64(&r[base + 5]);
            } else {
                total_prod += cell_f64(&r[base + 2]);
                total_inc += cell_f64(&r[base + 3]) + cell_f64(&r[base + 4]);
            }
        }
        let has_rows = !rows.is_empty();
        let mut queries = vec![Query { title: format!("Date: {today}"), names, rows, cols, group: 1, split: Some(("ClinicSplit".into(), Split::Value)), ..Default::default() }];
        if has_rows {
            let label = if both { "Total Production (Production + Adjustments - Write-off Ests - Write-off Adjs)" } else { "Total Production (Production + Adjustments - Write-offs)" };
            queries.push(Query {
                title: String::new(),
                names: vec!["Summary".into()],
                rows: vec![vec![Val::Str(format!("{label} {}", money(total_prod)))], vec![Val::Str(format!("Total Income (Pt Income + Ins Income): {}", money(total_inc)))]],
                cols: vec![qc("", 785.0, Kind::Str)],
                group: 2,
                ..Default::default()
            });
        }
        let date_range = if from == to { short_date_raw(from) } else { format!("{} - {}", short_date_raw(from), short_date_raw(to)) };
        let provs_sub = if o.all_provs { "All Providers".to_string() } else { o.prov_sel.iter().map(|i| o.provs[*i].abbr.clone()).collect::<Vec<_>>().join(", ") };
        let practice = self.db.pref("PracticeTitle")?.unwrap_or_default();
        Ok(Layout { title: "Daily Production and Income".into(), subtitles: vec![practice, date_range, provs_sub], queries }.render())
    }
}

/// decimal + decimal .ToString(): the larger scale of the two texts is kept.
fn decimal_text(v: f64, parts: &[String]) -> String {
    let scale = parts.iter().map(|p| p.split_once('.').map_or(0, |(_, f)| f.len())).max().unwrap_or(0);
    format!("{:.*}", scale, v)
}
