//! Outstanding Insurance Claims (FormRpOutstandingIns with RpOutstandingIns.GetOutInsClaims): the sent claims, filtered
//! by days old or a date range, provider, user assigned, custom tracking and error code, in the columns Display Fields
//! choose; assigning users (claim tracking rows), zeroing claims and the export.
use crate::format::{parse_short_date, short_date_raw};
use crate::report_daily::{cell_date, cell_f64, cell_text, text_rows};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// The window's filters.
#[derive(Clone, Debug)]
pub struct OutInsOpts {
    /// True: the Days Old tab; false: the Date Range tab.
    pub days_tab: bool,
    pub days_min: String,
    pub days_max: String,
    /// The date range tab (None = blank).
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
    /// 0 Date Sent, 1 Date Sent Orig, 2 Date of Service.
    pub filter_by: u8,
    /// 0 including, 1 excluding, 2 only preauths.
    pub preauth: u8,
    pub carrier: String,
    /// Providers for reports: (ProvNum, list text).
    pub provs: Vec<(i64, String)>,
    pub prov_all: bool,
    pub prov_sel: Vec<usize>,
    /// Users with ClaimSentEdit, not hidden; index 0 of the list is "Unassigned".
    pub users: Vec<Userod>,
    pub user_all: bool,
    /// Indexes into the list "Unassigned" + users.
    pub user_sel: Vec<usize>,
    /// Custom tracking definitions (not hidden).
    pub tracks: Vec<Def>,
    /// None: All.
    pub track_sel: Option<usize>,
    /// Claim error code definitions (not hidden); 0 = none.
    pub errors: Vec<Def>,
    /// 0: none; i: errors[i-1].
    pub error_sel: usize,
    pub ignore_custom: bool,
    /// comboClinics (All, includes hidden, Unassigned), All selected.
    pub clinics: crate::clinics_reports::ClinicCombo,
}

/// One claim found.
#[derive(Clone, Debug, Default)]
pub struct OutInsClaim {
    pub carrier_name: String,
    pub carrier_phone: String,
    pub claim_type: String,
    pub pat_f: String,
    pub pat_l: String,
    pub pat_mi: String,
    pub pat_num: i64,
    pub date_service: Option<NaiveDate>,
    pub date_sent: Option<NaiveDate>,
    pub date_orig_sent: Option<NaiveDate>,
    pub claim_fee: f64,
    pub claim_num: i64,
    pub clinic_num: i64,
    pub days_suppressed: i64,
    pub date_log: Option<NaiveDate>,
    pub error_def: i64,
    pub user_num: i64,
    pub group_num: String,
    pub group_name: String,
    pub sub_name: String,
    pub sub_dob: Option<NaiveDate>,
    pub sub_id: String,
    pub pat_dob: Option<NaiveDate>,
    pub track_def: i64,
}

/// The grid filled.
#[derive(Clone, Debug, Default)]
pub struct OutInsGrid {
    /// (heading, width, right aligned).
    pub columns: Vec<(String, i32, bool)>,
    pub rows: Vec<Vec<String>>,
    pub claims: Vec<OutInsClaim>,
    /// total.ToString("c").
    pub total: String,
    pub count: String,
}

/// DateTime.ToShortDateString of a date that may be MinValue.
fn sd(d: Option<NaiveDate>) -> String {
    short_date_raw(d.unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap()))
}

impl Session {
    /// FormRpOutIns_Load: the lists and the default filters (30 days old and older, or the same as a date range).
    pub fn out_ins_open(&mut self) -> Result<OutInsOpts> {
        let provs = self.daily_providers()?;
        let mut pl = vec![];
        for p in &provs {
            pl.push((p.prov_num, self.daily_prov_long_desc(p)?));
        }
        let groups: Vec<i64> = self.db.rows("SELECT DISTINCT UserGroupNum FROM grouppermission WHERE PermType = ?", (EnumPermType::ClaimSentEdit.0,))?.iter().map(|r| r[0].as_i64()).collect();
        let mut users = vec![];
        if !groups.is_empty() {
            let list = groups.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            users = self.db.select::<Userod>(&format!("WHERE IsHidden = 0 AND UserNum IN (SELECT UserNum FROM usergroupattach WHERE UserGroupNum IN ({list})) ORDER BY UserName"), ())?;
        }
        let tracks = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ClaimCustomTracking.0,))?;
        let errors = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::ClaimErrorCode.0,))?;
        let days_tab = self.db.pref("OutstandingInsReportDateFilterTab")?.as_deref().unwrap_or("0") == "0";
        let today = self.today();
        let mut clinics = crate::clinics_reports::ClinicCombo::load(&mut self.db, &self.user, true, true, true, "Unassigned")?;
        clinics.select_all();
        Ok(OutInsOpts {
            clinics,
            days_tab,
            days_min: "30".into(),
            days_max: String::new(),
            date_from: None,
            date_to: Some(today - chrono::Duration::days(30)),
            filter_by: 0,
            preauth: 0,
            carrier: String::new(),
            provs: pl,
            prov_all: true,
            prov_sel: vec![],
            users,
            user_all: true,
            user_sel: vec![],
            tracks,
            track_sel: None,
            errors,
            error_sel: 0,
            ignore_custom: false,
        })
    }

    /// GetDateFrom / GetDateTo for the tab shown (MinValue = None).
    pub fn out_ins_dates(&self, o: &OutInsOpts) -> (Option<NaiveDate>, NaiveDate) {
        let today = self.today();
        if o.days_tab {
            let num = |t: &str| t.trim().parse::<i64>().ok().filter(|x| *x > 0 && *x <= 50000);
            let to = num(&o.days_min).map_or(today, |d| today - chrono::Duration::days(d));
            let from = num(&o.days_max).map(|d| today - chrono::Duration::days(d));
            (from, to)
        } else {
            let to = o.date_to.map_or(today, |d| d.min(today));
            let from = o.date_from.map(|d| d.min(today));
            (from, to)
        }
    }

    /// Switching tabs (tabControlDate_SelectedIndexChanged / SetDates): both tabs show the dates of the one left.
    pub fn out_ins_switch_tab(&self, o: &mut OutInsOpts, days_tab: bool) {
        let (from, to) = self.out_ins_dates(o);
        o.days_tab = days_tab;
        let today = self.today();
        let mut from = from;
        if from.is_some_and(|f| f > to) {
            from = Some(to);
        }
        o.days_min = (today - to).num_days().to_string();
        o.days_max = from.map_or(String::new(), |f| (today - f).num_days().to_string());
        o.date_from = from;
        o.date_to = Some(to);
    }

    /// GetOutInsClaims.
    pub fn out_ins_claims(&mut self, o: &OutInsOpts) -> Result<Vec<OutInsClaim>> {
        let (from, to) = self.out_ins_dates(o);
        let col = match o.filter_by {
            1 => "claim.DateSentOrig",
            0 => "claim.DateSent",
            _ => "claim.DateService",
        };
        let mut q = "SELECT carrier.CarrierName, carrier.Phone carrierPhone, claim.ClaimType, claim.DateService, claim.DateSent, claim.DateSentOrig DateOrigSent, \
            claim.ClaimFee, claim.ClaimNum, claim.ClinicNum, insplan.GroupNum, insplan.GroupName, inssub.SubscriberID SubID,CONCAT(sub.LName,', ',sub.FName) SubName, \
            sub.Birthdate SubDOB, patient.FName PatFName, patient.LName PatLName, patient.MiddleI PatMiddleI, patient.PatNum, patient.Birthdate PatDOB, \
            definition.ItemValue DaysSuppressed,DATE(statusHistory.DateTimeEntry) DateLog, definition.DefNum CustomTrackingDefNum, statusHistory.TrackingErrorDefNum ErrorCodeDefNum, \
            COALESCE((SELECT claimtracking.UserNum FROM claimtracking WHERE claimtracking.TrackingType='ClaimUser' AND claimtracking.ClaimNum=claim.ClaimNum \
            AND claimtracking.DateTimeEntry=(SELECT MAX(cuser.DateTimeEntry) DateTimeEntry FROM claimtracking cuser WHERE cuser.ClaimNum=claim.ClaimNum AND cuser.TrackingType='ClaimUser') \
            GROUP BY claimtracking.ClaimNum),0) UserNum FROM carrier INNER JOIN insplan ON insplan.CarrierNum=carrier.CarrierNum INNER JOIN claim ON claim.PlanNum=insplan.PlanNum \
            AND claim.ClaimStatus='S' "
            .to_string();
        if let Some(f) = from {
            q += &format!("AND {col} >= {} ", f.format("'%Y-%m-%d'"));
        }
        q += &format!("AND {col} <= {} ", to.format("'%Y-%m-%d'"));
        let provs: Vec<i64> = if o.prov_all { o.provs.iter().map(|p| p.0).collect() } else { o.prov_sel.iter().map(|i| o.provs[*i].0).collect() };
        if !provs.is_empty() {
            q += &format!("AND claim.ProvTreat IN ({}) ", provs.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        let clinic_nums = o.clinics.nums(&mut self.db, &self.user)?;
        if !clinic_nums.is_empty() {
            q += &format!("AND claim.ClinicNum IN ({}) ", clinic_nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
        match o.preauth {
            1 => q += "AND claim.ClaimType!='Preauth' ",
            2 => q += "AND claim.ClaimType='Preauth' ",
            _ => {}
        }
        q += "LEFT JOIN definition ON definition.DefNum=claim.CustomTracking LEFT JOIN claimtracking statusHistory ON statusHistory.ClaimNum=claim.ClaimNum \
            AND statusHistory.TrackingDefNum=definition.DefNum AND statusHistory.DateTimeEntry=(SELECT MAX(ct.DateTimeEntry) FROM claimtracking ct WHERE ct.ClaimNum=claim.ClaimNum AND ct.TrackingDefNum!=0) \
            AND statusHistory.TrackingType='StatusHistory' INNER JOIN patient ON patient.PatNum=claim.PatNum LEFT JOIN inssub ON claim.InsSubNum = inssub.InsSubNum \
            LEFT JOIN patient sub ON inssub.Subscriber = sub.PatNum ";
        q += &format!("WHERE carrier.CarrierName LIKE '%{}%' ", o.carrier.trim().replace('\\', "\\\\").replace('\'', "\\'"));
        if !o.user_all {
            let users: Vec<i64> = o.user_sel.iter().map(|i| if *i == 0 { 0 } else { o.users[*i - 1].user_num }).collect();
            if !users.is_empty() {
                q += &format!("HAVING (UserNum IN ({}) ", users.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
                if users.contains(&0) {
                    q += " OR UserNum IS NULL";
                }
                q += ") ";
            }
        }
        q += "ORDER BY carrier.CarrierName,claim.DateService,patient.LName,patient.FName,claim.ClaimType";
        let rows = text_rows(&mut self.db, &q)?;
        let d = |v: &cd_model::table::Val| cell_date(v);
        let t = |v: &cd_model::table::Val| cell_text(v);
        let l = |v: &cd_model::table::Val| cell_f64(v) as i64;
        Ok(rows
            .iter()
            .map(|r| OutInsClaim {
                carrier_name: t(&r[0]),
                carrier_phone: t(&r[1]),
                claim_type: t(&r[2]),
                date_service: d(&r[3]),
                date_sent: d(&r[4]),
                date_orig_sent: d(&r[5]),
                claim_fee: cell_f64(&r[6]),
                claim_num: l(&r[7]),
                clinic_num: l(&r[8]),
                group_num: t(&r[9]),
                group_name: t(&r[10]),
                sub_id: t(&r[11]),
                sub_name: t(&r[12]),
                sub_dob: d(&r[13]),
                pat_f: t(&r[14]),
                pat_l: t(&r[15]),
                pat_mi: t(&r[16]),
                pat_num: l(&r[17]),
                pat_dob: d(&r[18]),
                days_suppressed: t(&r[19]).trim().parse().unwrap_or(0),
                date_log: d(&r[20]),
                track_def: l(&r[21]),
                error_def: l(&r[22]),
                user_num: l(&r[23]),
            })
            .collect())
    }

    /// FillGrid: the claims (on load, a custom tracking entry in the results unchecks Ignore custom tracking) in the
    /// Display Fields columns, with the total and the count.
    pub fn out_ins_fill(&mut self, o: &mut OutInsOpts, on_load: bool) -> Result<OutInsGrid> {
        let claims = self.out_ins_claims(o)?;
        if on_load && claims.iter().any(|c| c.track_def != 0) {
            o.ignore_custom = false;
        }
        let ctx = self.display_fields_ctx()?;
        let fields = self.display_fields_for(DisplayFieldCategory::OutstandingInsReport, &ctx)?;
        let mut g = OutInsGrid::default();
        for f in &fields {
            let heading = if f.description.is_empty() { f.internal_name.clone() } else { f.description.clone() };
            g.columns.push((heading, f.column_width, f.internal_name == "Amount"));
        }
        let track_all = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::ClaimCustomTracking.0,))?;
        let show_pat_num = self.db.pref("ReportsShowPatNum")?.as_deref() == Some("1");
        let clinics = self.db.select::<Clinic>("", ())?;
        let today = self.today();
        let mut total = 0.0;
        for c in claims {
            if !o.ignore_custom {
                let suppressed = c.date_log.unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap()).checked_add_signed(chrono::Duration::days(c.days_suppressed));
                if suppressed.is_none_or(|d| d > today) {
                    continue;
                }
            }
            if let Some(i) = o.track_sel {
                if c.track_def != o.tracks[i].def_num {
                    continue;
                }
            }
            if o.error_sel != 0 && o.errors[o.error_sel - 1].def_num != c.error_def {
                continue;
            }
            let mut cells = vec![];
            for f in &fields {
                cells.push(match f.internal_name.as_str() {
                    "Carrier" => c.carrier_name.clone(),
                    "Phone" => c.carrier_phone.clone(),
                    "Type" => match c.claim_type.as_str() {
                        "P" => "Pri",
                        "S" => "Sec",
                        "PreAuth" => "Preauth",
                        "Other" => "Other",
                        "Cap" => "Cap",
                        "Med" => "Medical",
                        _ => "Error",
                    }
                    .to_string(),
                    "User" => match self.db.select_one::<Userod>(c.user_num)? {
                        Some(u) if u.is_hidden => format!("{}(hidden)", u.user_name),
                        Some(u) => u.user_name,
                        None => String::new(),
                    },
                    "PatName" => {
                        let n = format!("{}, {} {}", c.pat_l, c.pat_f, c.pat_mi);
                        if show_pat_num {
                            format!("{}-{n}", c.pat_num)
                        } else {
                            n
                        }
                    }
                    "Clinic" => clinics.iter().find(|x| x.clinic_num == c.clinic_num).map(|x| x.abbr.clone()).unwrap_or_default(),
                    "DateService" => sd(c.date_service),
                    "DateSent" => sd(c.date_sent),
                    "DateSentOrig" => sd(c.date_orig_sent),
                    "TrackStat" => track_all.iter().find(|x| x.def_num == c.track_def).map_or("-".into(), |x| x.item_name.clone()),
                    "DateStat" => sd(c.date_log),
                    "Error" => o.errors.iter().find(|x| x.def_num == c.error_def).map_or("-".into(), |x| x.item_name.clone()),
                    "Amount" => format!("{:.2}", c.claim_fee),
                    "GroupNum" => c.group_num.clone(),
                    "GroupName" => c.group_name.clone(),
                    "SubName" => c.sub_name.clone(),
                    "SubDOB" => sd(c.sub_dob),
                    "SubID" => c.sub_id.clone(),
                    "PatDOB" => sd(c.pat_dob),
                    _ => "MISSING".into(),
                });
            }
            total += c.claim_fee;
            g.rows.push(cells);
            g.claims.push(c);
        }
        g.total = crate::format::currency(total);
        g.count = format!("{} {}", g.rows.len(), if g.rows.len() == 1 { "claim" } else { "claims" });
        Ok(g)
    }

    /// butPrint_Click / pd_PrintPage (landscape, logged "Outstanding insurance report printed"): "Outstanding
    /// Insurance Claims", the preauthorization choice, "Run On:" today and the providers, each 20 below the one before,
    /// then the grid at its columns' widths (it has a horizontal scroll bar) and "Total: $" right-aligned after it.
    pub fn out_ins_print(&mut self, o: &OutInsOpts, g: &OutInsGrid) -> Result<crate::grid_print::GridPrint> {
        use crate::grid_print::{ColAlign, GridPrint};
        let preauth = match o.preauth {
            0 => "Including Preauthorizations",
            1 => "Not Including Preauthorizations",
            _ => "Only Preauthorizations",
        };
        let provs = if o.prov_all {
            "For All Providers".to_string()
        } else {
            let mut names = vec![];
            for &i in &o.prov_sel {
                if let Some(p) = o.provs.get(i) {
                    names.push(self.formal_name(p.0)?);
                }
            }
            format!("For Providers: {}", names.join(", "))
        };
        let total: f64 = g.claims.iter().map(|c| c.claim_fee).sum();
        let title_h = crate::sheets_fill::measure::font_height("Arial", 13.0, true);
        Ok(GridPrint {
            headings: vec![
                ("Outstanding Insurance Claims".into(), 13.0, true),
                (preauth.into(), 10.0, true),
                (format!("Run On: {}", short_date_raw(self.today())), 10.0, true),
                (provs, 10.0, true),
            ],
            steps: vec![title_h, 20, 20, 20],
            columns: g.columns.iter().map(|(h, w, right)| (h.clone(), *w, if *right { ColAlign::Right } else { ColAlign::Left })).collect(),
            rows: g.rows.clone(),
            landscape: true,
            // Right-aligned to the margin bounds' right edge (center + bounds.Width / 2).
            total_line: Some((format!("Total: ${total:.2}"), (1100 - 50) / 2)),
            ..Default::default()
        })
    }

    /// AssignUserHelper with ClaimTrackings.Assign: each selected claim's ClaimUser tracking row set to the user (0
    /// removes it), inserting rows that don't exist.
    pub fn out_ins_assign(&mut self, claims: &[i64], user_num: i64) -> Result<()> {
        if claims.is_empty() {
            return fail("Please select at least one claim to assign a user.");
        }
        let list = claims.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let db_rows = self.db.select::<ClaimTracking>(&format!("WHERE TrackingType = 'ClaimUser' AND ClaimNum IN ({list})"), ())?;
        for c in claims {
            match db_rows.iter().find(|x| x.claim_num == *c) {
                None => {
                    if user_num != 0 {
                        let mut t = ClaimTracking { claim_num: *c, user_num, tracking_type: "ClaimUser".into(), ..Default::default() };
                        self.db.insert(&mut t)?;
                    }
                }
                Some(t) => {
                    if user_num == 0 {
                        self.db.execute("DELETE FROM claimtracking WHERE ClaimTrackingNum = ?", (t.claim_tracking_num,))?;
                    } else if t.user_num != user_num {
                        let mut n = t.clone();
                        n.user_num = user_num;
                        self.db.update(&n, t)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The checks before butZeroClaims asks: SecurityAdmin, a selection (all rows when none), no preauths.
    pub fn out_ins_zero_check(&mut self, claims: &[i64]) -> Result<()> {
        if !self.has_permission(EnumPermType::SecurityAdmin)? {
            return fail("Not authorized for\r\nSecurity Admin");
        }
        if claims.is_empty() {
            return fail("Please select an item first.");
        }
        for n in claims {
            if self.db.select_one::<Claim>(*n)?.is_some_and(|c| c.claim_type == "PreAuth") {
                return fail("Cannot clear preauths with zero dollar payments.");
            }
        }
        Ok(())
    }

    /// RpOutstandingIns.ZeroClaims (after OK): each claim received today with its unpaid claim procedures received at
    /// zero, and a ClaimSentEdit log entry.
    pub fn out_ins_zero(&mut self, claims: &[i64]) -> Result<()> {
        self.out_ins_zero_check(claims)?;
        let today = self.today();
        let user = self.user.clone();
        let mut primaries = vec![];
        for n in claims {
            let Some(c) = self.db.select_one::<Claim>(*n)? else { continue };
            let cps = self.db.select::<ClaimProc>("WHERE ClaimNum = ?", (*n,))?;
            let mut sum = (0.0, 0.0, 0.0);
            for cp in &cps {
                let mut x = cp.clone();
                if (cp.status == ClaimProcStatus::NotReceived || cp.status == ClaimProcStatus::Preauth) && cp.claim_payment_num == 0 && !cp.is_overpay {
                    x.status = ClaimProcStatus::Received;
                    x.ins_pay_amt = 0.0;
                    x.ins_pay_est = 0.0;
                    x.write_off = 0.0;
                    self.db.update(&x, cp)?;
                }
                sum.0 += x.ins_pay_amt;
                sum.1 += x.ins_pay_est;
                sum.2 += x.write_off;
            }
            let mut nc = c.clone();
            nc.claim_status = "R".into();
            nc.date_received = today;
            nc.ins_pay_amt = sum.0;
            nc.ins_pay_est = sum.1;
            nc.write_off = sum.2;
            self.db.update(&nc, &c)?;
            let text = format!(
                "Claim on Date Entry: {} and Date of Service: {} has been zeroed out.",
                short_date_raw(c.sec_date_entry),
                short_date_raw(c.date_service)
            );
            crate::security_log::write_full(&mut self.db, &user, EnumPermType::ClaimSentEdit, c.pat_num, &text, c.claim_num, c.sec_date_t_edit)?;
            if c.claim_type == "P" {
                primaries.push(c.claim_num);
            }
        }
        // Then the secondary claims of the primaries, figured again, when that's how the office works.
        if self.db.pref("ClaimPrimaryReceivedRecalcSecondary")?.as_deref() == Some("1") {
            self.recalc_secondaries_from(&primaries)?;
        }
        Ok(())
    }

    /// butExport: the headings and cells, tab separated.
    pub fn out_ins_export(&self, g: &OutInsGrid) -> String {
        let mut s = g.columns.iter().map(|c| format!("{}\t", c.0)).collect::<String>() + "\r\n";
        for r in &g.rows {
            s += &r.join("\t");
            s += "\r\n";
        }
        s
    }
}

/// A typed date for the Date Range tab.
pub fn out_ins_parse(text: &str) -> Option<NaiveDate> {
    parse_short_date(text)
}
