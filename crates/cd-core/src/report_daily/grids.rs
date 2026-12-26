//! The daily reports 24.3 shows as grids in their own windows: Incomplete Procedure Notes (FormRpProcNote), Patient
//! Portion Uncollected (FormRpPatPortionUncollected) and Unfinalized Insurance Payments (FormRpUnfinalizedInsPay).
use super::{cell_date, cell_f64, cell_text, n2, text_rows as super_rows};
use crate::format::{name_lf, parse_short_date, short_date_raw};
use crate::report::{col, col_r, ReportOutput, ReportTable};
use crate::{Result, Session};
use cd_model::*;
use chrono::Datelike;

/// Incomplete Procedure Notes options.
#[derive(Clone, Debug)]
pub struct ProcNoteOpts {
    pub from: String,
    pub to: String,
    pub no_notes: bool,
    pub unsigned: bool,
    pub show_excluded: bool,
    /// 0 by procedure, 1 by patient, 2 by date and patient.
    pub group_by: u8,
    pub provs: Vec<Provider>,
    /// None: All.
    pub prov_sel: Option<Vec<usize>>,
    /// comboClinics (All with hidden, Unassigned), shown with clinics on.
    pub clinics: crate::clinics_reports::ClinicCombo,
}

#[derive(Clone, Debug)]
pub struct DateRangeOpts {
    pub from: String,
    pub to: String,
    /// comboBoxClinicPicker (All with hidden, Unassigned), shown with clinics on.
    pub clinics: crate::clinics_reports::ClinicCombo,
}

#[derive(Clone, Debug)]
pub struct UnfinalizedOpts {
    pub carrier: String,
    /// None: all types; else Partial Payment (0) and/or Unfinalized Payment (1).
    pub types: Option<Vec<u8>>,
    /// comboClinics (All with hidden, Unassigned), shown with clinics on.
    pub clinics: crate::clinics_reports::ClinicCombo,
}

fn dt(text: &str) -> Result<chrono::NaiveDate> {
    if text.trim().is_empty() {
        return Ok(chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
    }
    parse_short_date(text).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))
}

fn sqld(x: chrono::NaiveDate) -> String {
    x.format("'%Y-%m-%d'").to_string()
}

impl Session {
    /// The grid windows' clinic picker: All (includes hidden), Unassigned, the user's clinics; starts on Unassigned at
    /// headquarters, else the current clinic.
    fn grid_clinics(&mut self) -> Result<crate::clinics_reports::ClinicCombo> {
        let user = self.user.clone();
        crate::clinics_reports::ClinicCombo::load(&mut self.db, &user, true, true, true, "Unassigned")
    }

    pub fn proc_note_open(&mut self) -> Result<ProcNoteOpts> {
        let today = short_date_raw(self.today());
        let provs = self.db.select::<Provider>("WHERE IsHidden = 0 AND IsHiddenReport = 0 AND ProvStatus != 2 ORDER BY ItemOrder", ())?;
        Ok(ProcNoteOpts {
            from: today.clone(),
            to: today,
            no_notes: self.db.pref("ReportsIncompleteProcsNoNotes")?.as_deref() == Some("1"),
            unsigned: self.db.pref("ReportsIncompleteProcsUnsigned")?.as_deref() == Some("1"),
            show_excluded: false,
            group_by: 0,
            provs,
            prov_sel: None,
            clinics: self.grid_clinics()?,
        })
    }

    /// FormRpProcNote.FillGrid (RpProcNote.GetData).
    pub fn proc_note_run(&mut self, o: &ProcNoteOpts) -> Result<ReportOutput> {
        let (from, to) = (dt(&o.from)?, dt(&o.to)?);
        let (fd, td) = (sqld(from), sqld(to));
        let excluded: Vec<String> = self.db.pref("ReportsIncompleteProcsExcludeCodes")?.unwrap_or_default().split(',').filter(|x| !x.is_empty()).map(|x| x.to_string()).collect();
        let (no_notes, unsigned) = (o.no_notes, o.unsigned);
        let mut where_no = String::new();
        let mut where_uns = String::new();
        let mut where_clause = String::new();
        if no_notes {
            where_no = format!(
                " LEFT JOIN ( SELECT procedurelog.PatNum,procedurelog.ProcDate,procnote.Note FROM procedurelog INNER JOIN procnote ON procnote.ProcNum=procedurelog.ProcNum \
                INNER JOIN procedurecode ON procedurecode.CodeNum=procedurelog.CodeNum AND procedurecode.ProcCode NOT IN ('D9986','D9987') \
                WHERE procedurelog.ProcDate BETWEEN {fd} AND {td} AND (procedurelog.ProcStatus=2 OR (procedurelog.ProcStatus=4 AND procedurecode.ProcCode='~GRP~')) \
                AND procnote.EntryDateTime=(SELECT MAX(lastnote.EntryDateTime) FROM procnote lastnote WHERE procnote.ProcNum=lastnote.ProcNum) \
                GROUP BY procedurelog.ProcNum HAVING LENGTH(procnote.Note)>0 ) hasNotes ON hasNotes.PatNum=procedurelog.PatNum AND hasNotes.ProcDate=procedurelog.ProcDate "
            );
            where_clause = "AND IF(procedurecode.ProcCode IN ('D9986','D9987'),(n1.Note LIKE '%\"\"%' OR n1.Note REGEXP '\\\\[Prompt:\"[a-zA-Z_0-9]+\"\\\\]'),TRUE) ".into();
            if !unsigned {
                where_clause += "AND (n1.ProcNum IS NOT NULL OR hasNotes.PatNum IS NULL)";
            }
        }
        if unsigned {
            if no_notes {
                where_clause += "AND (n1.ProcNum IS NOT NULL OR hasNotes.PatNum IS NULL OR unsignedNotes.ProcNum IS NOT NULL)";
            } else {
                where_clause += "AND (n1.ProcNum IS NOT NULL OR unsignedNotes.ProcNum IS NOT NULL)";
            }
            where_uns = " LEFT JOIN procnote unsignedNotes ON unsignedNotes.ProcNum=procedurelog.ProcNum AND unsignedNotes.Signature='' AND TRIM(unsignedNotes.Note)!='' \
                AND unsignedNotes.EntryDateTime= (SELECT MAX(n2.EntryDateTime) FROM procnote n2 WHERE unsignedNotes.ProcNum = n2.ProcNum) "
                .into();
        }
        let any = no_notes || unsigned;
        let mut q = "SELECT MAX(procedurelog.ProcDate) ProcDate,MAX(CONCAT(CONCAT(patient.LName, ', '),patient.FName)) PatName,procedurelog.PatNum, \
            (CASE WHEN COUNT(procedurelog.ProcNum)=1 THEN MAX(procedurecode.ProcCode) ELSE '' END) ProcCode, \
            (CASE WHEN COUNT(procedurelog.ProcNum)=1 THEN MAX(procedurecode.Descript) ELSE 'Multiple procedures' END) Descript, \
            (CASE WHEN COUNT(procedurelog.ProcNum)=1 THEN MAX(procedurelog.ToothNum) ELSE '' END) ToothNum, \
            (CASE WHEN COUNT(procedurelog.ProcNum)=1 THEN MAX(procedurelog.Surf) ELSE '' END) Surf "
            .to_string();
        if any {
            q += ",(CASE WHEN MAX(n1.ProcNum) IS NOT NULL THEN 'X' ELSE '' END) AS Incomplete ";
        }
        if no_notes {
            q += ",(CASE WHEN MAX(hasNotes.PatNum) IS NULL THEN 'X' ELSE '' END) AS HasNoNote ";
        }
        if unsigned {
            q += ",(CASE WHEN MAX(unsignedNotes.ProcNum) IS NOT NULL THEN 'X' ELSE '' END) AS HasUnsignedNote ";
        }
        q += &format!(
            " FROM procedurelog INNER JOIN patient ON procedurelog.PatNum = patient.PatNum INNER JOIN procedurecode ON procedurelog.CodeNum = procedurecode.CodeNum \
            {} JOIN procnote n1 ON procedurelog.ProcNum = n1.ProcNum AND (n1.Note LIKE '%\"\"%' OR n1.Note REGEXP '\\\\[Prompt:\"[a-zA-Z_0-9 ]+\"\\\\]') \
            AND n1.EntryDateTime= (SELECT MAX(n2.EntryDateTime) FROM procnote n2 WHERE n1.ProcNum = n2.ProcNum) {where_no} {where_uns} \
            WHERE procedurelog.ProcDate BETWEEN {fd} AND {td} AND (procedurelog.ProcStatus=2 OR (procedurelog.ProcStatus=4 AND procedurecode.ProcCode='~GRP~')) ",
            if any { "LEFT" } else { "INNER" }
        );
        if !o.show_excluded {
            q += &format!("AND procedurecode.ProcCode NOT IN ('{}') ", excluded.iter().map(|x| x.replace('\'', "\\'")).collect::<Vec<_>>().join("','"));
        }
        q += &where_clause;
        let provs: Vec<i64> = match &o.prov_sel {
            None => o.provs.iter().map(|p| p.prov_num).collect(),
            Some(sel) => sel.iter().map(|i| o.provs[*i].prov_num).collect(),
        };
        if !provs.is_empty() {
            q += &format!("AND procedurelog.ProvNum IN ({}) ", provs.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        let user = self.user.clone();
        let clinic_nums = o.clinics.nums(&mut self.db, &user)?;
        if !clinic_nums.is_empty() {
            q += &format!("AND procedurelog.ClinicNum IN ({}) ", clinic_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        q += match o.group_by {
            1 => "GROUP BY procedurelog.PatNum ",
            2 => "GROUP BY procedurelog.ProcDate,procedurelog.PatNum ",
            _ => "GROUP BY procedurelog.ProcNum ",
        };
        q += "ORDER BY ProcDate, LName";
        if std::env::var("RPT_SQL").is_ok() {
            eprintln!("{q}");
        }
        let rows = super_rows(&mut self.db, &q)?;
        let nomen: i64 = self.db.pref("UseInternationalToothNumbers")?.and_then(|v| v.parse().ok()).unwrap_or(0);
        let medical = self.db.pref("PracticeIsMedicalOnly")?.as_deref() == Some("1");
        let mut t = ReportTable { title: "Incomplete Procedure Notes".into(), ..Default::default() };
        t.columns = vec![col("Date", 80.0), col("Patient Name", 120.0), col("Code", 150.0), col("Description", 220.0)];
        if !medical {
            t.columns.extend([col("Tth", 30.0), col("Surf", 40.0)]);
        }
        if any {
            t.columns.push(col("Incomplete", 80.0));
        }
        if no_notes {
            t.columns.push(col("No Note", 60.0));
        }
        if unsigned {
            t.columns.push(col("Unsigned", 70.0));
        }
        for r in &rows {
            let date = cell_date(&r[0]).unwrap_or(chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
            let mut c = vec![short_date_raw(date), cell_text(&r[1]), cell_text(&r[3]), cell_text(&r[4])];
            if !medical {
                let tooth = cell_text(&r[5]);
                c.push(if tooth.is_empty() || nomen == 0 { tooth } else { crate::tooth_chart::display_graphic(&cell_text(&r[5]), nomen) });
                c.push(cell_text(&r[6]));
            }
            let mut k = 7;
            if any {
                c.push(cell_text(&r[k]));
                k += 1;
            }
            if no_notes {
                c.push(cell_text(&r[k]));
                k += 1;
            }
            if unsigned {
                c.push(cell_text(&r[k]));
            }
            t.rows.push(c);
        }
        Ok(ReportOutput { title: "Incomplete Procedure Notes".into(), tables: vec![t], ..Default::default() })
    }

    pub fn pat_portion_open(&mut self) -> Result<DateRangeOpts> {
        let today = short_date_raw(self.today());
        Ok(DateRangeOpts { from: today.clone(), to: today, clinics: self.grid_clinics()? })
    }

    /// FormRpPatPortionUncollected.FillGrid (RpPatPortionUncollected.GetPatUncollected).
    pub fn pat_portion_run(&mut self, o: &DateRangeOpts) -> Result<ReportOutput> {
        let (from, to) = (dt(&o.from)?, dt(&o.to)?);
        let (fd, td) = (sqld(from), sqld(to));
        let hidden: Vec<String> = self.db.select::<Def>("WHERE Category = ? AND ItemValue != ''", (DefCat::PaySplitUnearnedType.0,))?.iter().map(|x| x.def_num.to_string()).collect();
        let not_hidden = if hidden.is_empty() { String::new() } else { format!("AND paysplit.UnearnedType NOT IN ({}) ", hidden.join(",")) };
        let user = self.user.clone();
        let clinic_nums = o.clinics.nums(&mut self.db, &user)?;
        let where_clin = if o.clinics.enabled && !clinic_nums.is_empty() {
            format!(" AND procedurelog.ClinicNum IN({})", clinic_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
        } else {
            String::new()
        };
        let q = format!(
            "SELECT proc.PatNum, proc.ProcDate,CONCAT(patient.LName,', ',patient.FName) Patient,procedurecode.AbbrDesc,proc.Fee, proc.Fee-proc.InsEst PatPortion, \
            COALESCE(adj.adjAmt,0) Adjustment, COALESCE(pay.splitAmt,0) Payment, proc.Fee-proc.InsEst+COALESCE(adj.adjAmt,0)-COALESCE(pay.splitAmt,0) Uncollected \
            FROM ( SELECT procedurelog.ProcNum,procedurelog.CodeNum,procedurelog.ProcDate,procedurelog.PatNum, \
            procedurelog.ProcFee*(procedurelog.BaseUnits+procedurelog.UnitQty) -SUM(IF(claimproc.Status=7,claimproc.WriteOff,0)) Fee, \
            SUM(IF(claimproc.Status=0,claimproc.InsPayEst, IF(claimproc.Status IN(1,4),claimproc.InsPayAmt,0))) +SUM(IF(claimproc.Status NOT IN(7,9),claimproc.WriteOff,0)) InsEst \
            FROM procedurelog LEFT JOIN claimproc ON claimproc.ProcNum=procedurelog.ProcNum AND claimproc.Status IN (0,1,4,7) \
            WHERE procedurelog.ProcStatus=2 AND procedurelog.ProcDate BETWEEN {fd} AND {td}{where_clin} GROUP BY procedurelog.ProcNum ORDER BY NULL ) proc \
            INNER JOIN patient ON patient.PatNum=proc.PatNum INNER JOIN procedurecode ON procedurecode.CodeNum=proc.CodeNum \
            LEFT JOIN ( SELECT adjustment.ProcNum,SUM(adjustment.AdjAmt) - COALESCE(SUM(paysplit.SplitAmt),0) adjAmt FROM adjustment \
            LEFT JOIN paysplit ON paysplit.AdjNum = adjustment.AdjNum AND paysplit.AdjNum != 0 {not_hidden}WHERE adjustment.ProcNum!=0 \
            AND adjustment.ProcDate BETWEEN {fd} AND {td} GROUP BY adjustment.ProcNum ORDER BY NULL ) adj ON adj.ProcNum=proc.ProcNum \
            LEFT JOIN ( SELECT paysplit.ProcNum,SUM(paysplit.SplitAmt) splitAmt FROM paysplit WHERE paysplit.ProcNum!=0 {not_hidden}GROUP BY paysplit.ProcNum ORDER BY NULL ) pay ON pay.ProcNum=proc.ProcNum \
            WHERE proc.Fee-proc.InsEst+COALESCE(adj.adjAmt,0)-COALESCE(pay.splitAmt,0)>0.005 ORDER BY proc.ProcDate,patient.LName,patient.FName,procedurecode.ProcCode"
        );
        let rows = super_rows(&mut self.db, &q)?;
        let c = |x: &cd_model::table::Val| super::money(cell_f64(x));
        let mut t = ReportTable { title: "Patient Portion Uncollected".into(), ..Default::default() };
        t.columns = vec![col("Date", 90.0), col("Patient Name", 150.0), col("Procedure", 80.0), col_r("Fee", 60.0), col_r("Patient", 65.0), col_r("Adjustment", 75.0), col_r("Patient Paid", 90.0), col_r("Uncollected", 80.0)];
        for r in &rows {
            t.rows.push(vec![short_date_raw(cell_date(&r[1]).unwrap_or_default()), cell_text(&r[2]), cell_text(&r[3]), c(&r[4]), c(&r[5]), c(&r[6]), c(&r[7]), c(&r[8])]);
        }
        let _ = n2;
        // PrintReport: the rows as a ReportComplex (PatNum first, Tahoma 9), named "Patient Portion Uncollected".
        let mut subtitles = vec![self.db.pref("PracticeTitle")?.unwrap_or_default(), format!("{} - {}", short_date_raw(from), short_date_raw(to))];
        if o.clinics.enabled {
            let picked: Vec<&Clinic> = o.clinics.sel.iter().filter_map(|i| o.clinics.clinics.get(*i)).collect();
            subtitles.push(if picked.iter().any(|c| c.clinic_num == crate::clinics_reports::ClinicCombo::ALL) {
                "All Clinics (includes hidden)".to_string()
            } else {
                picked.iter().map(|c| if c.clinic_num == 0 { "Unassigned".to_string() } else { c.abbr.clone() }).collect::<Vec<_>>().join(", ")
            });
        }
        use super::{qc, Kind};
        let names = ["PatNum", "ProcDate", "Patient", "AbbrDesc", "Fee", "PatPortion", "Adjustment", "Payment", "Uncollected"].iter().map(|x| x.to_string()).collect();
        let cols = vec![
            qc("PatNum", 60.0, Kind::Int),
            qc("Date", 90.0, Kind::Date),
            qc("Patient Name", 150.0, Kind::Str),
            qc("Procedure", 80.0, Kind::Str),
            qc("Fee", 75.0, Kind::Num),
            qc("Patient", 75.0, Kind::Num),
            qc("Adjustment", 75.0, Kind::Num),
            qc("Patient Paid", 90.0, Kind::Num),
            qc("Uncollected", 80.0, Kind::Num),
        ];
        let q = super::Query { title: "Patient Portion Uncollected".into(), names, rows, cols, group: 1, ..Default::default() };
        let print = super::PrintOpts { name: "Patient Portion Uncollected".into(), sub_names: vec!["Practice Title".into(), "Dates of Report".into(), "Clinics".into()], ..Default::default() };
        let layout = super::Layout { title: "Patient Portion Uncollected".into(), subtitles, queries: vec![q], print }.render().layout;
        Ok(ReportOutput { title: "Patient Portion Uncollected".into(), tables: vec![t], layout, ..Default::default() })
    }

    pub fn unfinalized_open(&mut self) -> Result<UnfinalizedOpts> {
        Ok(UnfinalizedOpts { carrier: String::new(), types: None, clinics: self.grid_clinics()? })
    }

    /// FormRpUnfinalizedInsPay (RpUnfinalizedInsPay.GetUnfinalizedInsPay and FillGrid).
    pub fn unfinalized_run(&mut self, o: &UnfinalizedOpts) -> Result<ReportOutput> {
        let c = o.carrier.trim().replace('\\', "\\\\").replace('\'', "\\'");
        let q = format!(
            "SELECT partialpay.PayType,partialpay.PatNum,partialpay.ClaimPaymentNum,partialpay.ClinicNum,partialpay.CarrierName,partialpay.Date, \
            partialpay.DOS,partialpay.Amount,partialpay.ClaimNum,partialpay.CountPats FROM ( \
            SELECT 'PartialPayment' PayType,COALESCE(MAX(claimproc.PatNum),0) PatNum,MAX(claimpayment.ClaimPaymentNum) ClaimPaymentNum, \
            COUNT(DISTINCT claimproc.PatNum) CountPats,MAX(claimpayment.ClinicNum) ClinicNum,MAX(claimpayment.CarrierName) CarrierName, \
            MAX(claimpayment.CheckDate) Date,COALESCE(MAX(claimproc.ProcDate),'0001-01-01') DOS,MAX(claimpayment.CheckAmt) Amount,0 ClaimNum \
            FROM claimpayment LEFT JOIN claimproc ON claimproc.ClaimPaymentNum=claimpayment.ClaimPaymentNum WHERE claimpayment.IsPartial = 1 \
            AND claimpayment.CarrierName LIKE '%{c}%' GROUP BY claimpayment.ClaimPaymentNum UNION ALL \
            SELECT 'UnfinalizedPayment' PayType,MAX(claimproc.PatNum) PatNum,0 ClaimPaymentNum,1 CountPats,MAX(claimproc.ClinicNum) ClinicNum, \
            MAX(carrier.CarrierName) CarrierName,MAX(claimproc.DateCP) Date,MAX(claimproc.ProcDate) DOS,SUM(claimproc.InsPayAmt) Amount, claimproc.ClaimNum \
            FROM claimproc INNER JOIN insplan ON insplan.PlanNum=claimproc.PlanNum INNER JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum \
            AND carrier.CarrierName LIKE '%{c}%' WHERE claimproc.ClaimPaymentNum = 0 AND claimproc.InsPayAmt != 0 AND claimproc.Status IN(1,4,5) \
            AND claimproc.IsTransfer=0 GROUP BY claimproc.ClaimNum ) partialpay"
        );
        let rows = super_rows(&mut self.db, &q)?;
        let ce = o.clinics.enabled;
        let user = self.user.clone();
        let clinic_nums = o.clinics.nums(&mut self.db, &user)?;
        let all_clinics: Vec<Clinic> = if ce { self.db.select::<Clinic>("", ())? } else { vec![] };
        let mut t = ReportTable { title: "Unfinalized Insurance Payments".into(), ..Default::default() };
        t.columns = vec![col("Type", 120.0), col("Patient", 200.0), col("Carrier", 200.0)];
        if ce {
            t.columns.push(col("Clinic", 160.0));
        }
        t.columns.extend([col("Date", 90.0), col("Date of Service", 100.0), col("Amount", 90.0)]);
        for r in &rows {
            let kind: u8 = if cell_text(&r[0]) == "PartialPayment" { 0 } else { 1 };
            if let Some(types) = &o.types {
                if !types.contains(&kind) {
                    continue;
                }
            }
            // Clinics.GetClinic, else "Unassigned" as clinic 0.
            let clinic = all_clinics.iter().find(|c| c.clinic_num == cell_f64(&r[3]) as i64 && c.clinic_num != 0).cloned();
            let clinic_num = clinic.as_ref().map_or(0, |c| c.clinic_num);
            if ce && !clinic_nums.contains(&clinic_num) {
                continue;
            }
            let pat = self.db.select_one::<Patient>(cell_f64(&r[1]) as i64)?.unwrap_or_default();
            let mut name = name_lf(&pat.l_name, &pat.f_name, "", &pat.middle_i);
            if cell_f64(&r[9]) as i64 > 1 {
                name += " (multiple)";
            }
            let date = |v: &cd_model::table::Val| cell_date(v).unwrap_or(chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
            let dos = date(&r[6]);
            let mut row = vec![if kind == 0 { "Partial Payment".to_string() } else { "Unfinalized Payment".to_string() }, name, cell_text(&r[4])];
            if ce {
                row.push(match &clinic {
                    None => "Unassigned".to_string(),
                    Some(c) if c.is_hidden => format!("{} (Hidden)", c.abbr),
                    Some(c) => c.abbr.clone(),
                });
            }
            row.extend([
                short_date_raw(date(&r[5])),
                if dos.year() < 1880 { String::new() } else { short_date_raw(dos) },
                super::num_fmt(cell_f64(&r[7]), 2).replace(',', ""),
            ]);
            t.rows.push(row);
        }

        Ok(ReportOutput { title: "Unfinalized Insurance Payments".into(), tables: vec![t], ..Default::default() })
    }
}
