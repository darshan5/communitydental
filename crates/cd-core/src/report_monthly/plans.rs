//! Payment Plans (FormRpPayPlans with RpPayPlan.GetPayPlanTable).
use super::*;
use crate::{fail, Result, Session};

#[derive(Clone, Debug)]
pub struct PayPlansOpts {
    pub date_start: NaiveDate,
    pub date_end: NaiveDate,
    pub has_date_range: bool,
    /// None means "All" checked.
    pub provs: Option<Vec<i64>>,
    /// DisplayPayPlanType: 0 Patient, 1 Insurance, 2 Both.
    pub display: u8,
    pub hide_complete: bool,
    pub show_family_balance: bool,
    /// listClin with checkAllClin (clinics on).
    pub clinics: crate::clinics_reports::ClinicPick,
}

/// ToString("f") of a double, as .NET Framework writes it.
fn fmt_f(x: f64) -> String {
    fmt_n(x).replace(',', "")
}

impl Session {
    pub fn rpt_pay_plans_defaults(&mut self) -> PayPlansOpts {
        let t = self.today();
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicPick::load(&mut self.db, &user).unwrap_or_default();
        PayPlansOpts { date_start: t, date_end: t, has_date_range: true, provs: None, display: 2, hide_complete: true, show_family_balance: false, clinics }
    }

    pub fn rpt_pay_plans(&mut self, o: &PayPlansOpts) -> Result<ReportOutput> {
        if o.provs.as_ref().is_some_and(|p| p.is_empty()) {
            return fail("Please select at least one provider.");
        }
        if o.clinics.enabled && o.clinics.sel.is_empty() {
            return fail("Please select at least one clinic.");
        }
        if o.date_start > o.date_end {
            return fail("Start date cannot be greater than the end date.");
        }
        let on = o.clinics.enabled;
        let user = self.user.clone();
        // butOK_Click's listClinicNums: the selected rows' clinics, Union every clinic the user may see with All.
        let clin = if on { o.clinics.nums(&mut self.db, &user)? } else { vec![] };
        let v2 = self.rm_pref("PayPlansVersion")?.trim() == "2";
        let unearned: Vec<i64> = self
            .db
            .select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?
            .into_iter()
            .filter(|d| !d.item_value.is_empty())
            .map(|d| d.def_num)
            .collect();
        let mut q = "SELECT COALESCE(guar.FName,pat.FName) FName,COALESCE(guar.LName,pat.LName) LName,COALESCE(guar.MiddleI,pat.MiddleI) MiddleI,PlanNum,COALESCE(guar.Preferred,pat.Preferred) Preferred,PlanNum,\
COALESCE((SELECT SUM(Principal+Interest) FROM payplancharge WHERE payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=0 AND ChargeDate <= CURDATE()),0) '_accumDue', \
COALESCE((SELECT SUM(Interest) FROM payplancharge WHERE payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=0 AND ChargeDate <= CURDATE()),0) '_accumInt', \
COALESCE((SELECT SUM(SplitAmt) FROM paysplit WHERE paysplit.PayPlanNum=payplan.PayPlanNum "
            .to_string();
        if !unearned.is_empty() {
            q += &format!("AND paysplit.UnearnedType NOT IN ({}) ", super::aging::join(&unearned));
        }
        q += "AND paysplit.PayPlanNum!=0),0) '_paid', COALESCE((SELECT SUM(InsPayAmt) FROM claimproc WHERE claimproc.PayPlanNum=payplan.PayPlanNum AND claimproc.Status IN(1,4,5) AND claimproc.PayPlanNum!=0),0) '_insPaid', \
COALESCE(CASE WHEN payplan.IsDynamic=0 THEN (SELECT SUM(Principal) FROM payplancharge WHERE payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=0) \
WHEN payplan.IsDynamic=1 THEN dppprincipal.TotalPrincipal ELSE 0 END,0)'_principal', \
COALESCE((SELECT SUM(Principal) FROM payplancharge WHERE payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=1),0) '_credits', \
COALESCE((SELECT SUM(Principal) FROM payplancharge WHERE payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=1 AND ChargeDate > CURDATE()),0) '_notDue', \
COALESCE(guar.PatNum,pat.PatNum) PatNum, COALESCE(payplancharge.ProvNum,dppprincipal.ProvNum) ProvNum \
{CLIN},COALESCE((SELECT SUM(Interest) FROM payplancharge WHERE payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=0 AND ChargeDate <= CURDATE()),0) '_interest' \
FROM payplan LEFT JOIN patient guar ON guar.PatNum=payplan.Guarantor INNER JOIN patient pat ON pat.PatNum=payplan.PatNum LEFT JOIN payplancharge ON payplan.PayPlanNum=payplancharge.PayPlanNum \
LEFT JOIN (SELECT payplanlink.PayPlanNum,ROUND(SUM(CASE WHEN payplanlink.AmountOverride!=0 THEN payplanlink.AmountOverride ELSE (CASE WHEN payplanlink.LinkType=1 THEN adjustment.AdjAmt \
WHEN payplanlink.LinkType=2 THEN (CASE WHEN procedurelog.ProcStatus=1 THEN procedurelog.ProcFee-procedurelog.DiscountPlanAmt-procedurelog.Discount ELSE procedurelog.ProcFee END)*GREATEST(1,procedurelog.BaseUnits+procedurelog.UnitQty)\
ELSE 0 END)-COALESCE(sumsplit.SumSplit,0)+COALESCE(sumprocadj.SumProcAdj,0)-COALESCE(sumins.SumIns,0) END),2) AS 'TotalPrincipal' , COALESCE(procedurelog.ClinicNum,adjustment.ClinicNum,0) 'ClinicNum', \
COALESCE(procedurelog.ProvNum,adjustment.ProvNum) 'ProvNum'FROM payplanlink LEFT JOIN adjustment ON adjustment.AdjNum=payplanlink.FKey AND payplanlink.LinkType=1 \
LEFT JOIN procedurelog ON procedurelog.ProcNum=payplanlink.FKey AND payplanlink.LinkType=2 \
LEFT JOIN (SELECT paysplit.ProcNum,paysplit.AdjNum,SUM(paysplit.SplitAmt) AS 'SumSplit' FROM paysplit WHERE paysplit.PayPlanNum=0 AND paysplit.PayPlanChargeNum=0 GROUP BY paysplit.ProcNum,paysplit.AdjNum) \
AS sumsplit ON (payplanlink.FKey=sumsplit.ProcNum AND sumsplit.ProcNum!=0 AND payplanlink.LinkType=2) OR (payplanlink.FKey=sumsplit.AdjNum AND sumsplit.AdjNum!=0 AND payplanlink.LinkType=1) \
LEFT JOIN (SELECT adjustment.ProcNum, SUM(adjustment.AdjAmt) AS 'SumProcAdj' FROM adjustment GROUP BY adjustment.ProcNum) AS sumprocadj ON sumprocadj.ProcNum=procedurelog.ProcNum AND payplanlink.LinkType=2 \
LEFT JOIN (SELECT claimproc.ProcNum, SUM(CASE WHEN claimproc.Status IN (1,4,7,5) THEN claimproc.InsPayAmt+claimproc.WriteOff WHEN claimproc.Status IN (0,6,8,9) THEN claimproc.InsPayEst+(CASE \
WHEN claimproc.WriteOffEstOverride!=-1 THEN claimproc.WriteOffEstOverride WHEN claimproc.WriteOffEst!=-1 THEN claimproc.WriteOffEst ELSE 0 END) ELSE 0 END) AS 'SumIns' FROM claimproc GROUP BY claimproc.ProcNum) AS sumins \
ON procedurelog.ProcNum=sumins.ProcNum AND payplanlink.LinkType=2 GROUP BY payplanlink.PayPlanNum) AS dppprincipal ON dppprincipal.PayPlanNum=payplan.PayPlanNum AND payplan.IsDynamic=1 WHERE TRUE ";
        if o.has_date_range {
            q += &format!("AND payplan.PayPlanDate >= {} AND payplan.PayPlanDate <= {} ", qd(o.date_start), qd(o.date_end));
        }
        q = q.replace("{CLIN}", if on { ", COALESCE(payplancharge.ClinicNum,dppprincipal.ClinicNum,0) ClinicNum " } else { "" });
        if let Some(p) = &o.provs {
            q += &format!(" AND COALESCE(payplancharge.ProvNum,dppprincipal.ProvNum) IN({}) ", super::aging::join(p));
        }
        if on {
            q += &format!(" AND COALESCE(payplancharge.ClinicNum,dppprincipal.ClinicNum,0) IN({}) ", super::aging::join(&clin));
        }
        match o.display {
            1 => q += "AND payplan.PlanNum!=0 ",
            0 => q += "AND payplan.PlanNum=0 ",
            _ => {}
        }
        if o.hide_complete {
            q += "AND payplan.IsClosed=0 ";
        }
        q += if on { "GROUP BY FName,LName,MiddleI,Preferred,payplan.PayPlanNum ORDER BY ClinicNum,LName,FName" } else { "GROUP BY FName,LName,MiddleI,Preferred,payplan.PayPlanNum ORDER BY LName,FName" };
        let clinic_abbrs: std::collections::HashMap<i64, String> =
            if on { self.db.select::<cd_model::Clinic>("", ())?.into_iter().map(|c| (c.clinic_num, c.abbr)).collect() } else { Default::default() };
        // Each row's clinic name (clinics on), for the split tables and the totals.
        let mut row_clinic: Vec<String> = vec![];
        // famBal per row (the guarantor's BalTotal as decimal), summed into the totals' Fam Balance; 24.3 keeps the
        // last value when a row has no family lookup.
        let mut row_fam: Vec<f64> = vec![];
        let mut fam_bal = 0f64;
        let raw = self.db.rows_text(&q)?;
        let provs = self.db.select::<Provider>("ORDER BY ItemOrder", ())?;
        let mut rows = vec![];
        for r in &raw {
            let g = |i: usize| Raw::from_val(&r[i]);
            let plan_num = g(3).text();
            let princ = g(10).f();
            let interest = g(7).f();
            let paid = if plan_num == "0" { g(8).f() } else { g(9).f() };
            let accum_due = g(6).f();
            let prov = g(14).f() as i64;
            if on {
                let a = clinic_abbrs.get(&(g(15).f() as i64)).cloned().unwrap_or_default();
                row_clinic.push(if a.is_empty() { "Unassigned".into() } else { a });
            }
            let mut row = vec![
                s(provs.iter().rev().find(|p| p.prov_num == prov).map(|p| p.l_name.clone()).unwrap_or_default()),
                s(crate::format::name_lf(&g(1).text(), &g(0).text(), &g(4).text(), &g(2).text())),
                s(if plan_num != "0" { "X" } else { "" }),
                s(fmt_f(princ)),
                s(fmt_f(interest)),
                s(fmt_f(paid)),
                s(fmt_f(princ + interest - paid)),
                s(fmt_f(accum_due - paid)),
            ];
            if v2 {
                row.push(s(fmt_f((princ + interest - paid) - (accum_due - paid))));
            }
            if o.show_family_balance {
                let pat = g(13).f() as i64;
                let fam = self.db.rows(
                    "SELECT g.BalTotal,g.InsEst FROM patient p INNER JOIN patient g ON g.PatNum=p.Guarantor WHERE p.PatNum=?",
                    (pat,),
                )?;
                row.push(s(match fam.first() {
                    Some(f) => {
                        let (bal, est) = (Raw::from_val(&f[0]).f(), Raw::from_val(&f[1]).f());
                        fam_bal = bal;
                        // Decimal arithmetic, then ToString("F").
                        let cents = ((bal * 100.0).round() - (est * 100.0).round()) / 100.0;
                        fmt_f(cents)
                    }
                    None => {
                        fam_bal = 0.0;
                        String::new()
                    }
                }));
            }
            row_fam.push(fam_bal);
            rows.push(row);
        }
        let mut rep = Report::new("Payment Plans");
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(if o.has_date_range { format!("{} - {}", fmt_d(o.date_start), fmt_d(o.date_end)) } else { fmt_d(self.today()) });
        let mut qo = Query::new("");
        qo.col("Provider", 160.0, Kind::Str)
            .col("Guarantor", 160.0, Kind::Str)
            .col("Ins", 40.0, Kind::Str)
            .col("Princ", 100.0, Kind::Num)
            .col("Accum Int", 100.0, Kind::Num)
            .col("Paid", 100.0, Kind::Num)
            .col("Balance", 100.0, Kind::Num)
            .col("Due Now", 100.0, Kind::Num);
        if v2 {
            qo.col("Bal Not Due", 100.0, Kind::Num);
        }
        if o.show_family_balance {
            qo.col("Fam Balance", 100.0, Kind::Str);
            qo.suppress = vec![qo.cols.len() - 1];
        }
        // Printing: Ins centered, the amounts (and the family balance) right aligned, headings as their cells.
        let style = |cols: &[(String, f32, Kind)]| {
            let mut st = crate::report_daily::QStyle::default();
            for c in cols {
                if c.0 == "Ins" {
                    st = st.align_both("Ins", crate::report_complex::MIDDLE_CENTER);
                } else if c.2 == Kind::Num || c.0 == "Fam Balance" {
                    st = st.align_both(&c.0, crate::report_complex::MIDDLE_RIGHT);
                }
            }
            Some(st)
        };
        rep.print.landscape = true;
        rep.print.no_page_num = true;
        rep.named("PaymentPlans", &["PracticeTitle", "Date SubTitle"]);
        qo.style = style(&qo.cols);
        if !on {
            qo.rows = rows;
            rep.queries.push(qo);
            return Ok(rep.output());
        }
        // Clinics on: the table split by clinicName (one per run of a clinic, titled with it), then "Totals" with one
        // row per clinic (24.3's tableTotals, its numbers through ToString()).
        let mut totals: Vec<Vec<Raw>> = vec![];
        let mut i = 0;
        while i < rows.len() {
            let name = row_clinic[i].clone();
            let mut part = Query::new(name.clone());
            part.cols = qo.cols.clone();
            part.suppress = qo.suppress.clone();
            part.style = qo.style.clone();
            let mut sums = [0f64; 6];
            let mut fam_cents: i64 = 0;
            while i < rows.len() && row_clinic[i] == name {
                fam_cents += (row_fam[i] * 100.0).round() as i64;
                let r = &rows[i];
                let num = |k: usize| r[k].f();
                sums[0] += num(3);
                sums[1] += num(4);
                sums[2] += num(5);
                sums[3] += num(6);
                sums[4] += num(7);
                sums[5] += num(6) - num(7);
                part.rows.push(r.clone());
                i += 1;
            }
            rep.queries.push(part);
            let mut t = vec![s(name), Raw::F(sums[0]), Raw::F(sums[1]), Raw::F(sums[2]), Raw::F(sums[3]), Raw::F(sums[4])];
            if v2 {
                t.push(Raw::F(sums[5]));
            }
            if o.show_family_balance {
                // decimal.ToString(): no trailing zeros beyond the value's own scale.
                let v = fam_cents as f64 / 100.0;
                let mut txt = format!("{v:.2}");
                if fam_cents % 100 == 0 {
                    txt = format!("{}", fam_cents / 100);
                } else if fam_cents % 10 == 0 {
                    txt = format!("{v:.1}");
                }
                t.push(s(txt));
            }
            totals.push(t);
        }
        let mut qt = Query::new("Totals");
        qt.col("Clinic", 360.0, Kind::Str).col("Princ", 100.0, Kind::Num).col("Accum Int", 100.0, Kind::Num).col("Paid", 100.0, Kind::Num).col("Balance", 100.0, Kind::Num).col("Due Now", 100.0, Kind::Num);
        if v2 {
            qt.col("Bal Not Due", 100.0, Kind::Num);
        }
        if o.show_family_balance {
            qt.col("Fam Balance", 100.0, Kind::Str);
            qt.suppress = vec![qt.cols.len() - 1];
        }
        qt.rows = totals;
        qt.style = style(&qt.cols);
        rep.queries.push(qt);
        Ok(rep.output())
    }
}

#[derive(Clone, Debug, Default)]
pub struct InsPayPlansPastDueOpts {
    /// The "Days Past Due" box (PIn.Int, 0 when it does not parse).
    pub days_past_due: String,
    /// None: "All".
    pub provs: Option<Vec<i64>>,
    /// comboClinics (All with hidden, Unassigned), clinics on.
    pub clinics: crate::clinics_reports::ClinicCombo,
}

impl Session {
    /// FormRpInsPayPlansPastDue's Load: Days Past Due blank, all providers, the clinic picker as it starts.
    pub fn rpt_ins_pay_plans_defaults(&mut self) -> InsPayPlansPastDueOpts {
        let user = self.user.clone();
        let clinics = crate::clinics_reports::ClinicCombo::load(&mut self.db, &user, true, true, true, "Unassigned").unwrap_or_default();
        InsPayPlansPastDueOpts { days_past_due: String::new(), provs: None, clinics }
    }

    /// FormRpInsPayPlansPastDue: LoadData, FillGrid, and the grid as its Print button prints it.
    pub fn rpt_ins_pay_plans_past_due(&mut self, o: &InsPayPlansPastDueOpts) -> Result<ReportOutput> {
        let plans = self.rm_rows("SELECT PayPlanNum,PatNum,PlanNum FROM payplan WHERE payplan.PlanNum != 0 AND IsClosed = 0")?;
        if plans.is_empty() {
            return fail("There are no insurance payment plans past due.");
        }
        let nums: Vec<i64> = plans.iter().map(|r| r[0].f() as i64).collect();
        let list = super::aging::join(&nums);
        // PayPlanNum, ChargeDate, Principal, Interest, ProvNum: debits only, by date.
        let charges = self.rm_rows(&format!("SELECT PayPlanNum,ChargeDate,Principal,Interest,ProvNum,ClinicNum FROM payplancharge WHERE PayPlanNum IN ({list}) AND ChargeType=0 ORDER BY ChargeDate"))?;
        let user = self.user.clone();
        // HasClinicsEnabled && !IsAllSelected: the first charge's clinic must be among the picked ones.
        let all_clinics = !o.clinics.enabled || o.clinics.sel.contains(&0) && o.clinics.include_all;
        let clin = o.clinics.nums(&mut self.db, &user)?;
        let cps = self.rm_rows(&format!("SELECT PayPlanNum,DateCP,InsPayAmt FROM claimproc WHERE claimproc.PayPlanNum IN ({list}) AND claimproc.Status IN (1,4) ORDER BY claimproc.DateCP"))?;
        let today = self.today();
        let days_filter: i64 = o.days_past_due.trim().parse().unwrap_or(0);
        let provs = match &o.provs {
            Some(p) => p.clone(),
            None => self.report_providers()?.iter().map(|p| p.prov_num).collect(),
        };
        let date = |r: &Raw| crate::format::parse_db_date(&r.text()).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        let mut rows = vec![];
        for p in &plans {
            let pn = p[0].f() as i64;
            let mut ch: Vec<(NaiveDate, f64, f64, i64)> = charges.iter().filter(|c| c[0].f() as i64 == pn).map(|c| (date(&c[1]), c[2].f(), c[3].f(), c[4].f() as i64)).collect();
            let first_clinic = charges.iter().find(|c| c[0].f() as i64 == pn).map_or(0, |c| c[5].f() as i64);
            let mut last_pay = NaiveDate::from_ymd_opt(1, 1, 1).unwrap();
            for c in cps.iter().filter(|c| c[0].f() as i64 == pn) {
                last_pay = last_pay.max(date(&c[1]));
                let mut pay = c[2].f();
                for x in ch.iter_mut() {
                    if pay <= 0.0 {
                        break;
                    }
                    if pay >= x.2 {
                        pay -= x.2;
                        x.2 = 0.0;
                    } else {
                        x.2 -= pay;
                        pay = 0.0;
                    }
                    if pay >= x.1 {
                        pay -= x.1;
                        x.1 = 0.0;
                    } else {
                        x.1 -= pay;
                        pay = 0.0;
                    }
                }
            }
            let over: Vec<_> = ch.iter().filter(|x| x.0 < today && x.1 + x.2 > 0.0).collect();
            let (amt, count, days) = if over.is_empty() {
                (0.0, 0, 0)
            } else {
                (over.iter().map(|x| x.1 + x.2).sum::<f64>(), over.len(), (today - over.iter().map(|x| x.0).min().unwrap()).num_days())
            };
            if days_filter > days || days < 1 {
                continue;
            }
            if !ch.first().is_some_and(|x| provs.contains(&x.3)) {
                continue;
            }
            if !all_clinics && !clin.contains(&first_clinic) {
                continue;
            }
            let pat = self.rm_rows(&format!("SELECT LName,FName FROM patient WHERE PatNum={}", p[1].f() as i64))?;
            let name = pat.first().map(|r| format!("{}, {}", r[0].text(), r[1].text())).unwrap_or_else(|| ", ".into());
            let car = self.rm_rows(&format!(
                "SELECT carrier.CarrierName,carrier.Phone FROM insplan INNER JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum WHERE insplan.PlanNum={}",
                p[2].f() as i64
            ))?;
            let (cn, ph) = car.first().map(|r| (r[0].text(), r[1].text())).unwrap_or_default();
            rows.push(vec![s(name), s(fmt_d(last_pay)), s(count.to_string()), s(fmt_n(amt).replace(',', "")), s(days.to_string()), s(format!("{cn}\r\nPh: {ph}"))]);
        }
        let mut rep = Report::new("Outstanding Insurance Payment Plans");
        rep.sub(match &o.provs {
            None => "For All Providers".to_string(),
            Some(p) => format!("For Providers: {}", self.report_providers()?.iter().filter(|x| p.contains(&x.prov_num)).map(|x| x.abbr.clone()).collect::<Vec<_>>().join(", ")),
        });
        if o.clinics.enabled {
            rep.sub(format!("For Clinics: {}", o.clinics.selected_string()));
        }
        let mut qo = Query::new("");
        qo.col("Patient", 180.0, Kind::Str)
            .col("DateLastPmt", 90.0, Kind::Str)
            .col("#Overdue", 75.0, Kind::Str)
            .col("AmtOverdue", 90.0, Kind::Str)
            .col("DaysOverdue", 90.0, Kind::Str)
            .col("CarrierName/Phone", 180.0, Kind::Str);
        qo.rows = rows;
        // butPrint_Click / pd_PrintPage: the grid printed under the window's heading ("Outstanding Insurance Payment
        // Plans", the providers moved down the heading font's height, "For Clinics:" 20 more), the dynamic
        // CarrierName/Phone column filling the 825 wide control; logged "Outstanding insurance report printed".
        let clinics = format!("For Clinics: {}", o.clinics.selected_string());
        let mut columns: Vec<(String, i32, crate::grid_print::ColAlign)> = qo.cols.iter().map(|c| (c.0.clone(), c.1 as i32, crate::grid_print::ColAlign::Left)).collect();
        crate::grid_print::stretch_last(&mut columns, 825);
        let h13 = crate::sheets_fill::measure::font_height("Arial", 13.0, true);
        let grid = crate::grid_print::GridPrint {
            headings: vec![("Outstanding Insurance Payment Plans".into(), 13.0, true), (rep.subtitles[0].clone(), 10.0, true), (clinics, 10.0, true)],
            steps: vec![h13, h13, 20],
            columns,
            rows: qo.table().rows,
            ..Default::default()
        };
        rep.queries.push(qo);
        let mut out = rep.output();
        out.grid = Some((grid, "Outstanding insurance report printed".into()));
        Ok(out)
    }
}
