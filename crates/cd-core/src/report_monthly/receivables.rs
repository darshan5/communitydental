//! Receivables Breakdown (FormRpReceivablesBreakdown.butOK_Click with RpReceivablesBreakdown.GetRecvBreakdownTable).
use super::*;
use crate::{fail, Result, Session};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct ReceivablesOpts {
    pub date: NaiveDate,
    /// None: "Practice" (all providers).
    pub provs: Option<Vec<i64>>,
    /// Write-offs by insurance payment date (true) or procedure date.
    pub writeoff_pay: bool,
}

/// AccountModules.GetDynamicPayPlanCreditsString("") for all patients.
fn dpp_credits() -> &'static str {
    "SELECT payplanlink.AmountOverride,payplanlink.FKey,payplanlink.LinkType,payplanlink.SecDateTEntry, payplan.PatNum,payplan.dynamicPayPlanTPOption,payplan.PayPlanNum, \
prodlink.Fee,prodlink.Num,prodlink.ClinicNum,prodlink.ProvNum,prodlink.ProcStatus,prodlink.DiscountPlanAmt,prodlink.Discount,prodlink.ProdDate FROM payplanlink \
INNER JOIN payplan ON payplan.PayPlanNum = payplanlink.PayPlanNum LEFT JOIN ( SELECT procedurelog.PatNum, (procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits) \
+COALESCE(procAdj.AdjAmt,0)+COALESCE(procClaimProc.InsPay,0) +COALESCE(procClaimProc.WriteOff,0) +COALESCE(procSplit.SplitAmt,0) ) Fee, procedurelog.ProcNum Num,payplanlink.LinkType,\
payplanlink.PayPlanLinkNum,procedurelog.ClinicNum,procedurelog.ProvNum, procedurelog.ProcStatus,procedurelog.DiscountPlanAmt,procedurelog.Discount,procedurelog.ProcDate AS ProdDate \
FROM payplanlink INNER JOIN procedurelog ON procedurelog.ProcNum=payplanlink.FKey AND payplanlink.LinkType=2 LEFT JOIN ( SELECT SUM(adjustment.AdjAmt) AdjAmt,adjustment.ProcNum,\
adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum FROM adjustment GROUP BY adjustment.ProcNum,adjustment.PatNum,adjustment.ProvNum,adjustment.ClinicNum )procAdj \
ON procAdj.ProcNum=procedurelog.ProcNum AND procAdj.PatNum=procedurelog.PatNum AND procAdj.ProvNum=procedurelog.ProvNum AND procAdj.ClinicNum=procedurelog.ClinicNum \
LEFT JOIN ( SELECT SUM(COALESCE((CASE WHEN claimproc.Status IN ( 1,4,7 ) THEN claimproc.InsPayAmt WHEN claimproc.InsEstTotalOverride!=-1 THEN claimproc.InsEstTotalOverride \
ELSE claimproc.InsPayEst END),0)*-1) InsPay ,SUM(COALESCE((CASE WHEN claimproc.Status IN ( 1,4,7 ) THEN claimproc.WriteOff WHEN claimproc.WriteOffEstOverride!=-1 \
THEN claimproc.WriteOffEstOverride WHEN claimproc.WriteOffEst!=-1 THEN claimproc.WriteOffEst ELSE 0 END),0)*-1) WriteOff ,claimproc.ProcNum FROM claimproc \
WHERE claimproc.Status!=2 GROUP BY claimproc.ProcNum )procClaimProc ON procClaimProc.ProcNum=procedurelog.ProcNum LEFT JOIN ( SELECT SUM(paysplit.SplitAmt)*-1 SplitAmt,\
paysplit.ProcNum FROM paysplit WHERE paysplit.PayPlanNum=0 GROUP BY paysplit.ProcNum )procSplit ON procSplit.ProcNum=procedurelog.ProcNum UNION ALL \
SELECT adjustment.PatNum,adjustment.AdjAmt + COALESCE(adjSplit.SplitAmt,0) Fee,adjustment.AdjNum Num,payplanlink.LinkType ,payplanlink.PayPlanLinkNum,adjustment.ClinicNum,\
adjustment.ProvNum,'0','0','0',adjustment.AdjDate AS ProdDate FROM payplanlink INNER JOIN adjustment ON adjustment.AdjNum=payplanlink.FKey AND payplanlink.LinkType=1 \
LEFT JOIN ( SELECT SUM(COALESCE(paysplit.SplitAmt,0))*-1 SplitAmt,paysplit.AdjNum FROM paysplit WHERE paysplit.PayPlanNum=0 GROUP BY paysplit.AdjNum )adjSplit \
ON adjSplit.AdjNum=adjustment.AdjNum ) prodlink ON prodlink.PayPlanLinkNum=payplanlink.PayPlanLinkNum "
}

/// Decimal cents, as 24.3 adds the amounts with decimal.
fn cents(x: f64) -> i64 {
    (x * 100.0).round() as i64
}

impl Session {
    pub fn rpt_receivables_defaults(&mut self) -> ReceivablesOpts {
        ReceivablesOpts { date: self.today(), provs: None, writeoff_pay: true }
    }

    /// One of GetRecvBreakdownTable's tables, as (date, amount) rows.
    fn recv_table(&mut self, name: &str, provs: &[i64], wo_pay: bool, v2: bool, version: i64, b: &str, e: &str) -> Result<Vec<(NaiveDate, i64)>> {
        let list = super::aging::join(provs);
        let wp = |col: &str| if provs.is_empty() { String::new() } else { format!(" AND {col}ProvNum IN({list}) ") };
        let unearned: Vec<i64> = self
            .db
            .select::<Def>("WHERE Category = ?", (DefCat::PaySplitUnearnedType.0,))?
            .into_iter()
            .filter(|d| !d.item_value.is_empty())
            .map(|d| d.def_num)
            .collect();
        let w = wp("");
        let q = match name {
            "TableCharge" => {
                let mut q = format!(
                    "SELECT TranDate, SUM(Amt) Amt FROM ( SELECT procedurelog.ProcDate TranDate, SUM(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)) Amt FROM procedurelog \
WHERE procedurelog.ProcDate >= '{b}' AND procedurelog.ProcDate < '{e}' AND procedurelog.ProcStatus = 2 {w}GROUP BY procedurelog.ProcDate UNION ALL SELECT payplancharge.ChargeDate TranDate, \
-SUM(payplancharge.Principal) Amt FROM payplancharge WHERE payplancharge.ChargeDate >= '{b}' AND payplancharge.ChargeDate < '{e}' AND payplancharge.ChargeType = 1 {w}GROUP BY payplancharge.ChargeDate "
                );
                if version == 2 || version == 3 {
                    q += &format!(
                        "UNION ALL SELECT credit.ProdDate TranDate, -SUM(CASE WHEN credit.AmountOverride > 0 THEN credit.AmountOverride ELSE credit.Fee END) Amt FROM ({}) AS credit \
WHERE credit.ProdDate >= '{b}' AND credit.ProdDate < '{e}' {w}GROUP By credit.ProdDate ",
                        dpp_credits()
                    );
                }
                q + ")tran GROUP BY TranDate ORDER BY TranDate"
            }
            "TablePayPlanCharge" => format!(
                "SELECT payplancharge.ChargeDate, SUM(payplancharge.Principal + payplancharge.Interest) Amt FROM payplancharge WHERE payplancharge.ChargeType = 0 \
AND payplancharge.ChargeDate >= '{b}' AND payplancharge.ChargeDate < '{e}' {w}GROUP BY payplancharge.ChargeDate ORDER BY payplancharge.ChargeDate "
            ),
            "TableCapWriteoff" => {
                let d = if wo_pay { "DateCP" } else { "ProcDate" };
                format!("SELECT {d}, SUM(WriteOff) FROM claimproc WHERE {d} >= '{b}' AND {d} < '{e}' AND Status = '7' {} GROUP BY {d} ORDER BY {d}", wp("claimproc."))
            }
            "TableInsWriteoff" => {
                let (d, st) = if wo_pay { ("DateCP", "1,4,5") } else { ("ProcDate", "0,1,4,5") };
                format!("SELECT {d}, SUM(WriteOff) FROM claimproc WHERE {d} >= '{b}' AND {d} < '{e}' AND Status IN ({st}) {w} GROUP BY {d} ORDER BY {d}")
            }
            "TablePay" => {
                let mut q = format!("SELECT paysplit.DatePay,SUM(paysplit.splitamt) FROM paysplit WHERE paysplit.DatePay >= '{b}' AND paysplit.DatePay < '{e}' ");
                if !unearned.is_empty() {
                    q += &format!("AND paysplit.UnearnedType NOT IN ({}) ", super::aging::join(&unearned));
                }
                if !v2 {
                    q += "AND paysplit.PayPlanNum=0 ";
                }
                q + &wp("paysplit.") + " GROUP BY paysplit.DatePay ORDER BY DatePay"
            }
            "TableIns" => {
                let mut q = format!("SELECT DateCP,SUM(InsPayamt) FROM claimproc WHERE Status IN (1,4,5,7) AND DateCP >= '{b}' AND DateCP < '{e}' ");
                if !v2 {
                    q += "AND claimproc.PayPlanNum=0 ";
                }
                q + &wp("claimproc.") + " GROUP BY DateCP ORDER BY DateCP"
            }
            "TableAdj" => {
                if self.rm_pref("AgingProcLifo")?.trim() == "1" {
                    format!(
                        "SELECT TranDate, SUM(Amt) Amt FROM ( SELECT AdjDate TranDate, SUM(AdjAmt) Amt FROM adjustment WHERE ProcNum = 0 AND AdjDate >= '{b}' AND AdjDate < '{e}' {w} GROUP BY AdjDate \
UNION ALL SELECT AdjDate TranDate, SUM(AdjAmt) Amt FROM adjustment where ProcNum != 0 AND AdjAmt >= 0 AND AdjDate >= '{b}' AND AdjDate < '{e}' {w} GROUP BY AdjDate \
UNION ALL SELECT ProcDate TranDate, SUM(AdjAmt) Amt FROM adjustment WHERE ProcNum != 0 AND AdjAmt < 0 AND ProcDate >= '{b}' AND ProcDate < '{e}' {w} GROUP BY ProcDate ) tranadjustment \
GROUP BY TranDate ORDER BY TranDate"
                    )
                } else {
                    format!("SELECT AdjDate TranDate, SUM(AdjAmt) FROM adjustment WHERE  AdjDate >= '{b}' AND AdjDate < '{e}' {w} GROUP BY AdjDate ORDER BY AdjDate")
                }
            }
            "TableProduction" => format!(
                "SELECT TranDate, SUM(Amt) Amt FROM ( SELECT procedurelog.ProcDate TranDate, SUM(procedurelog.ProcFee*(procedurelog.UnitQty+procedurelog.BaseUnits)) Amt FROM procedurelog \
WHERE procedurelog.ProcDate >= '{b}' AND procedurelog.ProcDate < '{e}' AND procedurelog.ProcStatus = 2 {w}GROUP BY procedurelog.ProcDate )tran GROUP BY TranDate ORDER BY TranDate "
            ),
            "TablePayPlanCredit" => format!(
                "SELECT payplancharge.ChargeDate TranDate, SUM(payplancharge.Principal) Amt FROM payplancharge WHERE payplancharge.ChargeDate >= '{b}' AND payplancharge.ChargeDate < '{e}' \
AND payplancharge.ChargeType = 1 {w}GROUP BY payplancharge.ChargeDate ORDER BY payplancharge.ChargeDate "
            ),
            // Columns Amt, TranDate: swapped below, as ImportRow matches them by name.
            "TablePayPlanCreditDynamic" => format!(
                "SELECT credit.ProdDate TranDate,CASE WHEN credit.AmountOverride > 0 THEN credit.AmountOverride ELSE credit.Fee END Amt,credit.ProvNum FROM({}) AS credit GROUP BY TranDate \
HAVING TranDate >= '{b}' AND TranDate < '{e}' {}ORDER BY TranDate;",
                dpp_credits(),
                wp("credit.")
            ),
            _ => unreachable!(),
        };
        let rows = self.rm_rows(&q)?;
        Ok(rows.iter().map(|r| (crate::format::parse_db_date(&r[0].text()).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap()), cents(r[1].f()))).collect())
    }

    pub fn rpt_receivables(&mut self, o: &ReceivablesOpts) -> Result<ReportOutput> {
        if o.provs.as_ref().is_some_and(|p| p.is_empty()) {
            return fail("At least one provider must be selected.");
        }
        let version = self.rm_pref("PayPlansVersion")?.trim().parse::<i64>().unwrap_or(1);
        let v2 = version == 2;
        let provs = o.provs.clone().unwrap_or_default();
        let first = o.date.with_day(1).unwrap();
        let w_date = first.format("%Y-%m-%d").to_string();
        let next = (o.date + chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
        let mut names = vec!["TableProduction"];
        if v2 {
            names.extend(["TablePayPlanCredit", "TablePayPlanCreditDynamic", "TableCharge", "TablePayPlanCharge"]);
        }
        names.extend(["TableCapWriteoff", "TableInsWriteoff", "TablePay", "TableIns", "TableAdj"]);
        let fetch = |s: &mut Session, b: &str, e: &str| -> Result<BTreeMap<&'static str, Vec<(NaiveDate, i64)>>> {
            let mut m = BTreeMap::new();
            for n in &names {
                m.insert(*n, s.recv_table(n, &provs, o.writeoff_pay, v2, version, b, e)?);
            }
            let dynamic = m.remove("TablePayPlanCreditDynamic").unwrap_or_default();
            m.entry("TablePayPlanCredit").or_default().extend(dynamic);
            for n in ["TablePayPlanCredit", "TableCharge", "TablePayPlanCharge"] {
                m.entry(n).or_default();
            }
            Ok(m)
        };
        // Before the month: the starting receivable.
        let m = fetch(self, "0001-01-01", &w_date)?;
        let sum = |m: &BTreeMap<&str, Vec<(NaiveDate, i64)>>, n: &str, d: Option<NaiveDate>| -> i64 { m[n].iter().filter(|x| d.is_none_or(|d| x.0 == d)).map(|x| x.1).sum() };
        let start = (sum(&m, "TableProduction", None) - sum(&m, "TablePayPlanCredit", None) + sum(&m, "TablePayPlanCharge", None) + sum(&m, "TableAdj", None)
            - sum(&m, "TableCapWriteoff", None)
            - sum(&m, "TableInsWriteoff", None))
            - (sum(&m, "TablePay", None) + sum(&m, "TableIns", None));
        let m = fetch(self, &w_date, &next)?;
        let mut running = start;
        let c = |x: i64| Raw::F(x as f64 / 100.0);
        let mut rows = vec![];
        let mut d = first;
        while d <= o.date {
            let prod = sum(&m, "TableProduction", Some(d));
            let ppc = sum(&m, "TablePayPlanCredit", Some(d));
            let charge = sum(&m, "TableCharge", Some(d));
            let ppch = sum(&m, "TablePayPlanCharge", Some(d));
            let wo = sum(&m, "TableCapWriteoff", Some(d)) + sum(&m, "TableInsWriteoff", Some(d));
            let adj = sum(&m, "TableAdj", Some(d));
            let pay = sum(&m, "TablePay", Some(d));
            let ins = sum(&m, "TableIns", Some(d));
            let daily = (prod - ppc + ppch + adj - wo) - (pay + ins);
            running += daily;
            let mut row = vec![Raw::D(d.and_hms_opt(0, 0, 0).unwrap()), c(prod)];
            if v2 {
                row.extend([c(ppc), c(charge), c(ppch)]);
            }
            row.extend([c(adj), c(wo), c(pay), c(ins), c(daily), s(fmt_n(running as f64 / 100.0))]);
            rows.push(row);
            d += chrono::Duration::days(1);
        }
        let mut rep = Report::new("Receivables Breakdown");
        rep.sub(self.rm_pref("PracticeTitle")?);
        rep.sub(fmt_d(o.date));
        rep.sub(if provs.is_empty() {
            "All Providers".to_string()
        } else {
            self.report_providers()?.iter().filter(|p| provs.contains(&p.prov_num)).map(|p| p.abbr.clone()).collect::<Vec<_>>().join(", ")
        });
        let mut qo = Query::new(format!("Date: {}", fmt_d(self.today())));
        qo.col("Date", 72.0, Kind::Date).col("Production", 80.0, Kind::Num);
        if v2 {
            qo.col("PayPlanProd", 90.0, Kind::Num).col("Prod - PPProd", 85.0, Kind::Num).col("PayPlanCharges", 100.0, Kind::Num);
        }
        qo.col("Adjustment", 80.0, Kind::Num)
            .col("Write-off", 80.0, Kind::Num)
            .col("Payment", 80.0, Kind::Num)
            .col("InsPayment", 80.0, Kind::Num)
            .col("Daily A/R", 100.0, Kind::Num)
            .col("Ending A/R", 100.0, Kind::Str);
        qo.rows = rows;
        rep.queries.push(qo);
        rep.footer.push(if v2 {
            "Receivables Calculation: (Production - PayPlanProduction + PayPlanCharges + Adjustments - Write-offs) - (Payments + Insurance Payments)".into()
        } else {
            "Receivables Calculation: (Production + Adjustments - Write-offs) - (Payments + Insurance Payments)".into()
        });
        // Landscape with PayPlansVersion 2; the number cells MiddleRight, Ending A/R MiddleRight in bold; the
        // calculation centered under the table.
        rep.print.landscape = v2;
        rep.named("Receivables Breakdown", &["PracticeTitle", "Date SubTitle", "Provider SubTitle"]);
        rep.footer_font = Some(crate::report_complex::Font::tahoma(9.0, false));
        rep.footer_names = vec!["Desc".into()];
        rep.footer_align = Some(crate::report_complex::Align(crate::report_complex::VAlign::Middle, crate::report_complex::HAlign::Center));
        let mut st = crate::report_daily::QStyle::default();
        for c in rep.queries[0].cols.iter().skip(1) {
            st.aligns.push((c.0.clone(), crate::report_complex::Align(crate::report_complex::VAlign::Middle, crate::report_complex::HAlign::Far)));
        }
        st.bold.push("Ending A/R".into());
        rep.queries[0].style = Some(st);
        Ok(rep.output())
    }
}
