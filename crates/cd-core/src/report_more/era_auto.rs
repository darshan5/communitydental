//! ERAs Automatically Processed (FormRpEraAutoProcessed): the ERAs of a date range filtered by carrier, check or trace
//! number, auto-processing status and acknowledgement, with each ERA's estimate and payment totals; the claims of
//! the selected ERA and the claim adjustments of the selected claim; Acknowledge.
use crate::format::{parse_short_date, short_date_raw};
use crate::x835::{f2, f2_double, Attach, Era, ShortClaimProc, X12};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// The auto-processing statuses the list offers, in its order (X835AutoProcessed without None).
pub const AUTO_STATUSES: [(X835AutoProcessed, &str); 4] = [
    (X835AutoProcessed::SemiAutoIncomplete, "Semi-automatic Incomplete"),
    (X835AutoProcessed::SemiAutoComplete, "Semi-automatic Complete"),
    (X835AutoProcessed::FullAutoIncomplete, "Fully-automatic Incomplete"),
    (X835AutoProcessed::FullAutoComplete, "Fully-automatic Complete"),
];

#[derive(Clone, Debug)]
pub struct EraAutoOpts {
    pub from: String,
    pub to: String,
    pub carrier: String,
    pub check_trace: String,
    /// The auto-processing statuses chosen, in AUTO_STATUSES order.
    pub auto: [bool; 4],
    pub show_acknowledged: bool,
    /// EraShowStatusAndClinic: the Status column (and Clinic, with clinics on).
    pub show_status: bool,
    pub clinics_on: bool,
}

/// One ERA row: its etrans, its list row and the grid cells.
#[derive(Clone, Debug, Default)]
pub struct EraAutoRow {
    pub etrans: Etrans,
    pub e835: Etrans835,
    pub cells: Vec<String>,
}

/// The selected ERA's claims (gridClaims) with the ERA they come from.
#[derive(Clone, Debug, Default)]
pub struct EraAutoClaims {
    pub era: Era,
    pub columns: Vec<(String, i32)>,
    pub rows: Vec<Vec<String>>,
    /// Per row: the ERA claim's index and its attached claim (0 when none).
    pub claim_index: Vec<usize>,
    pub claim_num: Vec<i64>,
}

/// X835Status.GetDescription.
fn status_descript(s: X835Status) -> &'static str {
    match s.0 {
        0 => "None",
        1 => "Unprocessed",
        2 => "Partial",
        3 => "NotFinalized",
        4 | 5 => "Finalized*",
        6 => "Finalized",
        _ => "",
    }
}

/// CalcWriteOffEstSumForRow: the override when set, else the estimate when set.
fn writeoff_est_sum(cps: &[&ShortClaimProc]) -> f64 {
    let mut sum = 0.0;
    for c in cps {
        if c.write_off_est_override != -1.0 {
            sum += c.write_off_est_override;
        } else if c.write_off_est != -1.0 {
            sum += c.write_off_est;
        }
    }
    sum
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    parse_short_date(s.trim()).or_else(|| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())
}

impl Session {
    /// FormRpEraAutoProcessed_Load (SetFiltersAndDefaults) and Shown's entry.
    pub fn era_auto_open(&mut self) -> Result<EraAutoOpts> {
        let today = self.today();
        let show_status = self.db.pref("EraShowStatusAndClinic")?.as_deref() == Some("1");
        let clinics_on = self.db.pref("EasyNoClinics")?.as_deref() != Some("1");
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, EnumPermType::InsPayCreate, 0, "Window 'ERA's Automatically Processed' opened.", 0)?;
        Ok(EraAutoOpts {
            from: short_date_raw(today - chrono::Duration::days(7)),
            to: short_date_raw(today),
            carrier: String::new(),
            check_trace: String::new(),
            auto: [true; 4],
            show_acknowledged: false,
            show_status,
            clinics_on,
        })
    }

    /// The ERA grid's columns (FillGridEras).
    pub fn era_auto_columns(o: &EraAutoOpts) -> Vec<(String, i32)> {
        let mut c: Vec<(String, i32)> = vec![("Patient Name".into(), 250), ("Carrier Name".into(), 250)];
        if o.show_status {
            c.push(("Status".into(), 80));
        }
        c.push(("Date".into(), 80));
        if o.show_status && o.clinics_on {
            c.push(("Clinic".into(), 80));
        }
        for h in ["EraPaid", "InsEst", "InsPaid", "InsVar", "W/O Est", "Writeoff", "W/O Var"] {
            c.push((h.into(), 63));
        }
        c
    }

    /// FillGridEras: missing list rows added for the dates (AddMissingEtrans835s), then GetEraDataFiltered with every
    /// ERA status, and each row's totals from the claims attached to it.
    pub fn era_auto_fill(&mut self, o: &EraAutoOpts) -> Result<Vec<EraAutoRow>> {
        // dateRangePicker: a blank box is no limit (MinValue).
        let from = if o.from.trim().is_empty() { None } else { Some(parse_date(&o.from).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?) };
        let to = if o.to.trim().is_empty() { None } else { Some(parse_date(&o.to).ok_or_else(|| crate::Error("Please fix data entry errors first.".into()))?) };
        self.era_add_missing_etrans835s(from.or(Some(NaiveDate::from_ymd_opt(1, 1, 1).unwrap())), to.or(Some(NaiveDate::from_ymd_opt(9999, 12, 31).unwrap())))?;
        let auto: Vec<i64> = AUTO_STATUSES.iter().zip(o.auto).filter(|(_, on)| *on).map(|(a, _)| a.0 .0).collect();
        let esc = |s: &str| s.to_lowercase().trim().replace('\\', "\\\\").replace('\'', "\\'");
        // Etrans835s.GetFiltered.
        let mut sql = "SELECT etrans835.* FROM etrans835 INNER JOIN etrans on etrans.EtransNum=etrans835.EtransNum ".to_string();
        let mut join = vec![];
        if !o.carrier.is_empty() {
            join.push(format!("LOWER(TRIM(etrans835.PayerName)) LIKE '%{}%'", esc(&o.carrier)));
        }
        if !o.check_trace.is_empty() {
            join.push(format!("LOWER(TRIM(etrans835.TransRefNum)) LIKE '%{}%'", esc(&o.check_trace)));
        }
        join.push("etrans835.Status IN (0,1,2,3,4,5,6)".into());
        if !o.show_acknowledged {
            join.push("etrans835.IsApproved=0".into());
        }
        if !auto.is_empty() {
            join.push(format!("etrans835.AutoProcessed IN ({})", auto.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(",")));
        }
        sql += &format!(" AND {}", join.join(" AND "));
        let mut wh = vec![];
        if let Some(d) = from {
            wh.push(format!("DATE(etrans.DateTimeTrans) >= {}", d.format("'%Y-%m-%d'")));
        }
        if let Some(d) = to {
            wh.push(format!("DATE(etrans.DateTimeTrans) <= {}", d.format("'%Y-%m-%d'")));
        }
        if !wh.is_empty() {
            sql += &format!(" WHERE {}", wh.join(" AND "));
        }
        let nums: Vec<i64> = self.db.rows_text(&sql.replacen("SELECT etrans835.*", "SELECT etrans835.Etrans835Num", 1))?.into_iter().map(|r| r[0].as_i64()).collect();
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let e835s = self.db.select::<Etrans835>(&format!("WHERE Etrans835Num IN ({})", nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")), ())?;
        let etrans_nums: Vec<String> = nums.iter().filter_map(|n| e835s.iter().find(|e| e.etrans835_num == *n)).map(|e| e.etrans_num.to_string()).collect();
        // Etranss.GetMany: in the order the server returns them.
        let etranss = self.db.query::<Etrans>(&format!("SELECT * FROM etrans WHERE EtransNum IN ({})", etrans_nums.join(",")), ())?;
        let attaches = self.era_attaches_for_etrans(false, &etranss.iter().map(|e| e.etrans_num).collect::<Vec<_>>())?;
        let claim_nums: Vec<i64> = attaches.iter().map(|a| a.a.claim_num).collect();
        let cps = self.era_short_claim_procs(&claim_nums)?;
        let mut out = vec![];
        for et in etranss {
            let Some(e) = e835s.iter().find(|e| e.etrans_num == et.etrans_num).cloned() else { continue };
            let row_attaches: Vec<&Attach> = attaches.iter().filter(|a| a.a.etrans_num == et.etrans_num).collect();
            let row_claims: Vec<i64> = row_attaches.iter().map(|a| a.a.claim_num).collect();
            let row_cps: Vec<&ShortClaimProc> = cps.iter().filter(|c| row_claims.contains(&c.claim_num)).collect();
            let ins_est: f64 = row_cps.iter().map(|c| c.ins_pay_est).sum();
            let ins_paid: f64 = row_cps.iter().map(|c| c.ins_pay_amt).sum();
            let wo: f64 = row_cps.iter().map(|c| c.write_off).sum();
            let wo_est = writeoff_est_sum(&row_cps);
            let mut cells = vec![e.patient_name.clone(), e.payer_name.clone()];
            if o.show_status {
                cells.push(status_descript(e.status).into());
            }
            cells.push(short_date_raw(et.date_time_trans.date()));
            if o.show_status && o.clinics_on {
                let mut clinics: Vec<i64> = vec![];
                for a in &row_attaches {
                    if !clinics.contains(&a.clinic_num) {
                        clinics.push(a.clinic_num);
                    }
                }
                cells.push(match clinics.len() {
                    0 => String::new(),
                    1 if clinics[0] == 0 => "Unassigned".into(),
                    1 => self.db.select_one::<Clinic>(clinics[0])?.map(|c| c.abbr).unwrap_or_default(),
                    _ => "(Multiple)".into(),
                });
            }
            cells.push(f2_double(e.ins_paid));
            cells.push(f2_double(ins_est));
            cells.push(f2_double(ins_paid));
            cells.push(f2_double(ins_est - ins_paid));
            cells.push(f2_double(wo_est));
            cells.push(f2_double(wo));
            cells.push(f2_double(wo_est - wo));
            out.push(EraAutoRow { etrans: et, e835: e, cells });
        }
        Ok(out)
    }

    /// AcknowledgeErasSelected: IsApproved set on each selected ERA not yet acknowledged; without Show Acknowledged,
    /// those rows leave the grid. Errors when nothing is selected, or every selected ERA was already acknowledged.
    pub fn era_auto_acknowledge(&mut self, rows: &mut Vec<EraAutoRow>, selected: &[usize], show_acknowledged: bool) -> Result<()> {
        if selected.is_empty() {
            return fail("No ERAs are selected.");
        }
        let mut sel = selected.to_vec();
        sel.sort();
        let mut made = false;
        for &i in sel.iter().rev() {
            let Some(r) = rows.get_mut(i) else { continue };
            if r.e835.is_approved {
                continue;
            }
            let old = r.e835.clone();
            r.e835.is_approved = true;
            self.db.update(&r.e835, &old)?;
            made = true;
            if !show_acknowledged {
                rows.remove(i);
            }
        }
        if !made {
            return fail("All selected ERAs are already acknowledged.");
        }
        Ok(())
    }

    /// FillGridClaims for the selected ERA.
    pub fn era_auto_claims(&mut self, row: &EraAutoRow, clinics_on: bool) -> Result<EraAutoClaims> {
        let etrans = &row.etrans;
        let text = self.etrans_message(etrans.etrans_message_text_num)?;
        let x = X12::parse(&text).map_err(crate::Error)?;
        if x.tran_set_ids().len() >= 2 && etrans.tran_set_id835.is_empty() {
            return fail("This 835 holds more than one EOB without a choice saved; picking one (FormEtrans835PickEob) is not built yet in this program.");
        }
        let attaches: Vec<Etrans835Attach> = self.era_attaches_for_etrans(true, &[etrans.etrans_num])?.into_iter().map(|a| a.a).collect();
        let era = self.era_load(&x, &etrans.tran_set_id835, etrans, Some(&attaches))?;
        let (attaches, cps) = self.era_refresh(&era)?;
        let claim_nums: Vec<i64> = era.claims.iter().map(|c| c.claim_num).filter(|n| *n != 0).collect();
        // Hx835_ShortClaim.GetClaimsFromClaimNums.
        let short: Vec<(i64, i64, String)> = if claim_nums.is_empty() {
            vec![]
        } else {
            self.db
                .rows(&format!("SELECT ClaimNum,ClinicNum,ClaimType FROM claim WHERE ClaimNum IN ({})", claim_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")), ())?
                .into_iter()
                .map(|r| (r[0].as_i64(), r[1].as_i64(), r[2].as_str()))
                .collect()
        };
        // Hx835_ShortClaimProc.GetUnsentForProcNums.
        let proc_nums: Vec<i64> = cps.iter().map(|c| c.proc_num).filter(|n| *n != 0).collect();
        let unsent: Vec<(i64, i64)> = if proc_nums.is_empty() {
            vec![]
        } else {
            self.db
                .rows(
                    &format!(
                        "SELECT claimproc.ClaimNum,claimproc.ProcNum FROM claimproc INNER JOIN claim ON claimproc.ClaimNum=claim.ClaimNum AND claim.ClaimStatus IN('U','H','I','W') WHERE claimproc.ProcNum IN({})",
                        proc_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")
                    ),
                    (),
                )?
                .into_iter()
                .map(|r| (r[0].as_i64(), r[1].as_i64()))
                .collect()
        };
        let mut columns: Vec<(String, i32)> = vec![("Recd".into(), 65), ("Patient Name".into(), 250), ("Type".into(), 80), ("DateService".into(), 80)];
        if clinics_on {
            columns.push(("Clinic".into(), 80));
        }
        for h in ["EraPaid", "InsEst", "InsPaid", "InsVar", "W/O Est", "Writeoff", "W/O Var"] {
            columns.push((h.into(), 60));
        }
        for h in ["Supp?", "ClaimAdj?", "MoreClaims?"] {
            columns.push((h.into(), 65));
        }
        let mut out = EraAutoClaims { columns, ..Default::default() };
        for (i, c) in era.claims.iter().enumerate() {
            let sc = short.iter().find(|s| s.0 == c.claim_num);
            let status = if era.is_processed(i, &cps, &attaches) {
                "X".to_string()
            } else if (c.is_attached_to_claim && c.claim_num == 0) || !c.is_attached_to_claim {
                "No Claim Attached".to_string()
            } else {
                String::new()
            };
            let mut date = short_date_raw(c.date_service_start);
            if c.date_service_end > c.date_service_start {
                date += &format!(" to {}", short_date_raw(c.date_service_end));
            }
            let (mut ty, mut clinic, mut ins_est, mut ins_paid, mut ins_var, mut wo, mut wo_est, mut wo_var, mut more) =
                (String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new());
            if let Some(sc) = sc {
                let for_claim: Vec<&ShortClaimProc> = cps.iter().filter(|x| x.claim_num == sc.0).collect();
                // Enum.TryParse: an unknown type stays Primary.
                ty = match sc.2.as_str() {
                    "S" => "Secondary",
                    "PreAuth" => "PreAuth",
                    "Other" => "Other",
                    "Cap" => "Capitation",
                    _ => "Primary",
                }
                .into();
                clinic = if sc.1 == 0 { String::new() } else { self.db.select_one::<Clinic>(sc.1)?.map(|c| c.abbr).unwrap_or_default() };
                if clinic.is_empty() {
                    clinic = "Unassigned".into();
                }
                let pay: f64 = for_claim.iter().map(|x| x.ins_pay_amt).sum();
                let est: f64 = for_claim.iter().map(|x| x.ins_pay_est).sum();
                let w: f64 = for_claim.iter().map(|x| x.write_off).sum();
                let we = writeoff_est_sum(&for_claim);
                ins_est = f2_double(est);
                ins_paid = f2_double(pay);
                ins_var = f2_double(est - pay);
                wo = f2_double(w);
                wo_est = f2_double(we);
                wo_var = f2_double(we - w);
                // FilterClaimProcsForUnsentClaims.
                if let Some(first) = for_claim.first() {
                    let procs: Vec<i64> = for_claim.iter().map(|x| x.proc_num).collect();
                    if unsent.iter().any(|(cn, pn)| *cn != first.claim_num && procs.contains(pn)) {
                        more = "X".into();
                    }
                }
            }
            let supp = if era.is_supplemental(i, &attaches, &cps) { "X" } else { "" };
            let adj = if c.procs.iter().any(|p| !p.adjustments.is_empty()) { "X" } else { "" };
            let mut cells = vec![status, c.patient_name.to_string(), ty, date];
            if clinics_on {
                cells.push(clinic);
            }
            cells.extend([f2(c.ins_paid), ins_est, ins_paid, ins_var, wo_est, wo, wo_var, supp.into(), adj.into(), more]);
            out.rows.push(cells);
            out.claim_index.push(i);
            out.claim_num.push(sc.map_or(0, |s| s.0));
        }
        out.era = era;
        Ok(out)
    }

    /// FillGridClaimProcedureAdjustments: each procedure with adjustments, numbered from 1.
    pub fn era_auto_adjustments(era: &Era, claim_index: usize) -> Vec<Vec<String>> {
        let mut rows = vec![];
        let Some(c) = era.claims.get(claim_index) else { return rows };
        let mut n = 1;
        for p in &c.procs {
            if p.adjustments.is_empty() {
                continue;
            }
            for a in &p.adjustments {
                rows.push(vec![n.to_string(), p.proc_code_billed.clone(), a.adjust_remarks.clone(), a.reason_descript.clone(), f2(a.adj_amt)]);
            }
            n += 1;
        }
        rows
    }

    /// GoToAccountForHx835_Claim: the attached claim's patient; else Select Patient's search by the ERA's name.
    pub fn era_auto_account_patient(&mut self, era: &Era, claim_index: usize) -> Result<i64> {
        let Some(c) = era.claims.get(claim_index) else { return fail("No claim is selected.") };
        if c.claim_num != 0 {
            if let Some(cl) = self.db.select_one::<Claim>(c.claim_num)? {
                return Ok(cl.pat_num);
            }
        }
        // PtTableSearchParams(false, last, first, ...): no limit, inactive and archived not hidden or shown, merged off.
        let o = crate::patient_select::PatSearch {
            do_limit: false,
            l_name: c.patient_name.lname.clone(),
            f_name: c.patient_name.fname.clone(),
            hide_inactive: false,
            show_merged: false,
            ..Default::default()
        };
        let r = self.patient_search(&o)?;
        match r.patients.len() {
            0 => fail("Patient could not be found.  Please manually attach to a claim and try again."),
            1 => Ok(r.patients[0].pat_num),
            _ => fail("Multiple patients with same name found.  Please manually attach to a claim and try again."),
        }
    }
}
