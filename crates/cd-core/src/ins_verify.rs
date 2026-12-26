//! The Insurance Verification list (FormInsVerificationList with InsVerifies.GetVerifyGridList, CleanupInsVerifyRows,
//! SetTimeAvailableForVerify and InsVerifyHists.InsertFromInsVerify) and Setup > Appointments > Insurance Verification
//! (FormInsVerificationSetup). Batch verification through the eligibility service needs a live connection.
use crate::format::{name_fl, short_date_raw, short_time};
use crate::{fail, Result, Session};
use cd_model::table::{MIN_DATE, MIN_DATETIME};
use cd_model::*;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use std::cmp::Ordering;

/// One side of a row: the insverify row with the columns the list query adds.
#[derive(Clone, Debug, Default)]
pub struct IvRec {
    pub iv: InsVerify,
    pub pat_num: i64,
    pub plan_num: i64,
    pub pat_plan_num: i64,
    pub clinic_name: String,
    pub patient_name: String,
    pub carrier_name: String,
    pub appt: NaiveDateTime,
    pub apt_num: i64,
}

/// InsVerifyGridObject: the patient-enrollment side, the plan-benefit side, or both.
#[derive(Clone, Debug, Default)]
pub struct IvObj {
    pub pat: Option<IvRec>,
    pub plan: Option<IvRec>,
    pub medicaid: bool,
}

impl IvObj {
    pub fn pat_plan_num(&self) -> i64 {
        self.pat.as_ref().or(self.plan.as_ref()).map_or(0, |r| r.pat_plan_num)
    }
    pub fn pat_num(&self) -> i64 {
        self.pat.as_ref().or(self.plan.as_ref()).map_or(0, |r| r.pat_num)
    }
    pub fn both(&self) -> bool {
        self.pat.is_some() && self.plan.is_some()
    }
    pub fn only_pat(&self) -> bool {
        self.pat.is_some() && self.plan.is_none()
    }
    pub fn only_ins(&self) -> bool {
        self.plan.is_some() && self.pat.is_none()
    }
}

/// What a Verify button verifies (PlanToVerify).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanToVerify {
    PatientEligibility,
    InsuranceBenefits,
    Both,
}

/// The list's boxes.
#[derive(Clone, Debug)]
pub struct IvFilter {
    /// -1 All Users, 0 Unassigned.
    pub user_verify: i64,
    pub user_verify_saved: i64,
    /// 0: Unassign.
    pub user_assign: i64,
    /// -1 All, 0 Unassigned.
    pub clinics: Vec<i64>,
    /// -1 or 0: All.
    pub regions: Vec<i64>,
    pub status_filter: i64,
    pub status_assign: i64,
    pub carrier: String,
    /// Standard: appointment scheduled days, patient enrollment days, benefit eligibility days; then Medicaid's three.
    pub days: [String; 6],
    /// 0 Verification List, 1 Assign Standard, 2 Assign Medicaid.
    pub tab: usize,
    /// The verification list's 0 Current, 1 Past Due.
    pub sub: usize,
    pub note_standard: String,
    pub note_medicaid: String,
}

impl Default for IvFilter {
    fn default() -> Self {
        IvFilter {
            user_verify: -1,
            user_verify_saved: 0,
            user_assign: 0,
            clinics: vec![],
            regions: vec![-1],
            status_filter: 0,
            status_assign: 0,
            carrier: String::new(),
            days: Default::default(),
            tab: 0,
            sub: 0,
            note_standard: String::new(),
            note_medicaid: String::new(),
        }
    }
}

/// A grid row: the object and its cells.
#[derive(Clone, Debug, Default)]
pub struct IvRow {
    pub obj: IvObj,
    pub cells: Vec<String>,
    kind: String,
    clinic: String,
    next: NaiveDateTime,
    carrier: String,
}

/// FormInsVerificationList as filled.
#[derive(Clone, Debug, Default)]
pub struct IvView {
    pub filter: IvFilter,
    pub clinics_on: bool,
    /// The statuses (not hidden): (def, name).
    pub statuses: Vec<(i64, String)>,
    /// The region list (with clinics, when regions are used).
    pub regions: Option<Vec<(i64, String)>>,
    /// The clinic list: (clinic, abbr), -1 being All and 0 Unassigned.
    pub clinic_list: Vec<(i64, String)>,
    /// Users in the region (hidden too), and those with insurance assigned.
    pub users_region: Vec<Userod>,
    pub users_assigned: Vec<Userod>,
    pub rows: Vec<IvRow>,
}

impl IvView {
    /// The grid's columns.
    pub fn columns(&self) -> Vec<(&'static str, f32)> {
        let mut c = vec![("Type", 45.0)];
        if self.clinics_on {
            c.push(("Clinic", 90.0));
        }
        c.extend([("Patient", 120.0), ("Appt Date Time", 130.0), ("Carrier", 160.0), ("Last Verified", 90.0), ("Status", 110.0)]);
        if self.filter.tab == 0 {
            c.push(("Status Date", 80.0));
        }
        c.push(("Assigned to", 120.0));
        c
    }

    /// The user name the assign boxes show.
    pub fn assign_text(&self) -> String {
        if self.filter.user_assign == 0 {
            return "Unassign".into();
        }
        self.users_region.iter().find(|u| u.user_num == self.filter.user_assign).map(|u| u.user_name.clone()).unwrap_or_default()
    }
}

/// FillDisplayInfo's boxes.
#[derive(Clone, Debug, Default)]
pub struct IvDetail {
    pub subscriber: String,
    pub subscriber_birthdate: String,
    pub subscriber_ssn: String,
    pub subscriber_id: String,
    pub group_name: String,
    pub group_num: String,
    pub plan_note: String,
    pub carrier: String,
    pub carrier_phone: String,
    pub employer: String,
    pub note: String,
    pub pat_birthdate: String,
}

/// .NET's culture string compare, approximated: letters without case first, then lower case first.
fn culture_cmp(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| b.cmp(a))
}

/// ValidNum (0 to 99999 here; blank is 0).
fn days(t: &str) -> Option<i64> {
    days_min(t, 0)
}

fn days_min(t: &str, min: i64) -> Option<i64> {
    let t = t.trim();
    if t.is_empty() {
        return Some(0);
    }
    t.parse::<i64>().ok().filter(|v| (min..=99_999).contains(v))
}

impl Session {
    fn iv_pref(&mut self, name: &str) -> Result<i64> {
        Ok(self.db.pref(name)?.and_then(|v| v.trim().parse().ok()).unwrap_or(0))
    }

    fn iv_bool(&mut self, name: &str) -> Result<bool> {
        Ok(self.db.pref(name)?.as_deref() == Some("1"))
    }

    /// ListInsVerify_Click and FormInsVerificationList_Load: the permission, the boxes from the preferences, the
    /// clean-up of stale assignments, then FillControls.
    pub fn ins_verify_open(&mut self) -> Result<IvView> {
        self.require(EnumPermType::InsuranceVerification)?;
        let mut v = IvView { clinics_on: crate::clinics::enabled(&mut self.db)?, ..Default::default() };
        if v.clinics_on {
            v.filter.clinics.push(-1);
        }
        if self.iv_bool("InsVerifyDefaultToCurrentUser")? {
            v.filter.user_verify = self.user.user_num;
        }
        let names = [
            "InsVerifyAppointmentScheduledDays",
            "InsVerifyPatientEnrollmentDays",
            "InsVerifyBenefitEligibilityDays",
            "InsVerifyAppointmentScheduledDaysMedicaid",
            "InsVerifyPatientEnrollmentDaysMedicaid",
            "InsVerifyBenefitEligibilityDaysMedicaid",
        ];
        for (i, n) in names.iter().enumerate() {
            v.filter.days[i] = self.iv_pref(n)?.to_string();
        }
        let today = self.today();
        let a = days(&v.filter.days[0]).unwrap_or(0);
        let b = days(&v.filter.days[3]).unwrap_or(0);
        self.ins_verify_cleanup(today, today + Duration::days(a), today + Duration::days(b))?;
        self.ins_verify_fill(&mut v)?;
        Ok(v)
    }

    /// The InsVerifyMedicaidFilingCodes preference, and every other filing code (with 0) for the standard list.
    fn iv_filing_codes(&mut self) -> Result<(Vec<i64>, Vec<i64>)> {
        let all: Vec<i64> = self.db.rows_text("SELECT InsFilingCodeNum FROM insfilingcode ORDER BY ItemOrder")?.iter().map(|r| r[0].as_i64()).collect();
        let medicaid: Vec<i64> =
            self.db.pref("InsVerifyMedicaidFilingCodes")?.unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(|s| s.trim().parse().unwrap_or(0)).collect();
        let mut standard: Vec<i64> = all.into_iter().filter(|x| !medicaid.contains(x)).collect();
        standard.push(0);
        Ok((standard, medicaid))
    }

    /// InsVerifies.CleanupInsVerifyRows: assignments older than 30 days with no appointment in the window are cleared.
    pub fn ins_verify_cleanup(&mut self, start: NaiveDate, end_standard: NaiveDate, end_medicaid: NaiveDate) -> Result<()> {
        let (standard, medicaid) = self.iv_filing_codes()?;
        let today = self.today();
        let q = |d: NaiveDate| format!("'{}'", d.format("%Y-%m-%d"));
        let old = q(today - Duration::days(30));
        let std_list = standard.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let med_list = medicaid.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut sql = format!(
            "SELECT InsVerifyNum FROM ( SELECT InsVerifyNum,patplan.PatNum,insplan.FilingCode FROM patplan INNER JOIN inssub ON inssub.InsSubNum=patplan.InsSubNum \
             INNER JOIN insplan ON insplan.PlanNum=inssub.PlanNum AND insplan.HideFromVerifyList=0 INNER JOIN insverify ON VerifyType=1 AND insverify.FKey=insplan.PlanNum \
             WHERE insverify.DateLastAssigned>'0001-01-01' AND insverify.DateLastAssigned<{old} UNION SELECT InsVerifyNum,patplan.PatNum,insplan.FilingCode FROM patplan \
             INNER JOIN inssub ON inssub.InsSubNum=patplan.InsSubNum INNER JOIN insplan ON insplan.PlanNum=inssub.PlanNum INNER JOIN insverify ON VerifyType=2 \
             AND insverify.FKey=patplan.PatPlanNum WHERE insverify.DateLastAssigned>'0001-01-01' AND insverify.DateLastAssigned<{old} ) insverifies \
             LEFT JOIN appointment ON appointment.PatNum=insverifies.PatNum AND appointment.AptStatus IN (1,2) AND (((DATE(appointment.AptDateTime) BETWEEN {} AND {}) \
             AND insverifies.FilingCode IN({std_list}))",
            q(start),
            q(end_standard)
        );
        if !med_list.is_empty() {
            sql += &format!(" OR ((DATE(appointment.AptDateTime) BETWEEN {} AND {}) AND insverifies.FilingCode IN({med_list}))", q(start), q(end_medicaid));
        }
        sql += ") GROUP BY insverifies.InsVerifyNum HAVING MAX(appointment.AptNum) IS NULL";
        let nums: Vec<String> = self.db.rows_text(&sql)?.iter().map(|r| r[0].as_i64().to_string()).collect();
        if nums.is_empty() {
            return Ok(());
        }
        self.db.execute(
            &format!("UPDATE insverify SET insverify.DateLastAssigned='0001-01-01', insverify.DefNum=0, insverify.Note='', insverify.UserNum=0 WHERE insverify.InsVerifyNum IN ({})", nums.join(",")),
            (),
        )?;
        Ok(())
    }

    /// FillControls: the combo boxes, the users and the grid.
    pub fn ins_verify_fill(&mut self, v: &mut IvView) -> Result<()> {
        v.statuses = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::InsuranceVerificationStatus.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        if v.clinics_on {
            self.iv_fill_clinics(v)?;
        }
        self.iv_fill_users(v)?;
        self.iv_fill_grid(v)
    }

    fn iv_fill_clinics(&mut self, v: &mut IvView) -> Result<()> {
        let user = self.user.clone();
        let for_user = crate::clinics::for_user(&mut self.db, &user, false)?;
        let mut regions = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::Regions.0,))?;
        if regions.is_empty() {
            v.regions = None;
            v.filter.regions = vec![-1];
        } else {
            regions.retain(|r| for_user.iter().any(|c| c.region == r.def_num));
            v.regions = Some(regions.into_iter().map(|d| (d.def_num, d.item_name)).collect());
        }
        let enterprise = self.iv_bool("EnterpriseApptList")?;
        let all_ok = !user.clinic_is_restricted && !enterprise;
        let region_sel = !v.filter.regions.contains(&0) && !v.filter.regions.contains(&-1);
        let mut list = vec![];
        if all_ok {
            list.push((-1, "All".to_string()));
        }
        for c in &for_user {
            if region_sel && !v.filter.regions.contains(&c.region) {
                continue;
            }
            list.push((c.clinic_num, c.abbr.clone()));
        }
        if !user.clinic_is_restricted && !region_sel {
            list.push((0, "Unassigned".to_string()));
        }
        let mut sel: Vec<i64> = list.iter().map(|x| x.0).filter(|n| v.filter.clinics.contains(n)).collect();
        if sel.is_empty() {
            if let Some(f) = list.first() {
                sel.push(f.0);
            }
        }
        v.clinic_list = list;
        v.filter.clinics = sel;
        self.ins_verify_clinics_chosen(v);
        Ok(())
    }

    /// UpdateSelectedClinicNums.
    pub fn ins_verify_clinics_chosen(&mut self, v: &mut IvView) {
        let f = &mut v.filter;
        if f.clinics.contains(&-1) && f.clinics.len() > 1 {
            f.clinics.retain(|x| *x != -1);
        }
        if f.clinics.is_empty() {
            let enterprise = self.db.pref("EnterpriseApptList").ok().flatten().as_deref() == Some("1");
            if v.clinics_on && !self.user.clinic_is_restricted && !enterprise {
                f.clinics.push(-1);
            } else {
                f.clinics.push(0);
            }
        }
    }

    /// listBoxVerifyRegions_MouseUp.
    pub fn ins_verify_regions_chosen(&mut self, v: &mut IvView, chosen: Vec<i64>) {
        let mut r = chosen;
        if (r.contains(&-1) || r.contains(&0)) && r.iter().any(|x| *x != 0 && *x != -1) {
            r.retain(|x| *x != -1 && *x != 0);
        }
        if r.is_empty() {
            r.push(-1);
        }
        v.filter.regions = r;
    }

    /// FillUsers with Userods.GetUsersForVerifyList.
    fn iv_fill_users(&mut self, v: &mut IvView) -> Result<()> {
        let mut clinics: Vec<i64> = vec![];
        if !v.filter.clinics.contains(&-1) {
            clinics = v.filter.clinics.clone();
        } else if v.filter.regions.iter().any(|x| *x != 0 && *x != -1) {
            let regs = v.filter.regions.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            for r in self.db.rows_text(&format!("SELECT ClinicNum FROM clinic WHERE Region IN ({regs})"))? {
                if !clinics.contains(&r[0].as_i64()) {
                    clinics.push(r[0].as_i64());
                }
            }
        }
        v.users_region = self.users_for_verify_list(&clinics, true, true)?;
        v.users_assigned = self.users_for_verify_list(&clinics, false, false)?;
        Ok(())
    }

    /// Userods.GetUsersForVerifyList.
    pub fn users_for_verify_list(&mut self, clinics: &[i64], assigning: bool, include_hidden: bool) -> Result<Vec<Userod>> {
        let mut in_verify: Vec<i64> = self.db.rows_text("SELECT DISTINCT UserNum FROM insverify")?.iter().map(|r| r[0].as_i64()).collect();
        let users = self.db.query_text::<Userod>("SELECT * FROM userod ORDER BY UserName")?;
        let mut in_clinic: Vec<i64> = vec![];
        if !clinics.is_empty() {
            for c in clinics {
                for r in self.db.rows_text(&format!("SELECT DISTINCT UserNum FROM userclinic WHERE ClinicNum={c}"))? {
                    in_clinic.push(r[0].as_i64());
                }
            }
            in_clinic.extend(users.iter().filter(|u| !u.is_hidden && u.user_num_cemt == 0 && !u.clinic_is_restricted).map(|u| u.user_num));
            in_clinic.dedup();
            let mut seen = vec![];
            in_clinic.retain(|x| if seen.contains(x) { false } else { seen.push(*x); true });
            if !in_clinic.is_empty() {
                in_verify.retain(|x| in_clinic.contains(x));
            }
            let add: Vec<i64> = users.iter().filter(|u| in_verify.contains(&u.user_num) && !u.clinic_is_restricted).map(|u| u.user_num).collect();
            in_verify.extend(add);
            let mut seen = vec![];
            in_verify.retain(|x| if seen.contains(x) { false } else { seen.push(*x); true });
        }
        let groups: Vec<i64> = self.db.rows_text(&format!("SELECT DISTINCT UserGroupNum FROM grouppermission WHERE PermType={}", EnumPermType::InsPlanVerifyList.0))?.iter().map(|r| r[0].as_i64()).collect();
        let mut with_perm_nums: Vec<i64> = vec![];
        if !groups.is_empty() {
            let g = groups.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            with_perm_nums = self.db.rows_text(&format!("SELECT UserNum FROM usergroupattach WHERE UserGroupNum IN ({g})"))?.iter().map(|r| r[0].as_i64()).collect();
        }
        let with_perm: Vec<Userod> = users.into_iter().filter(|u| with_perm_nums.contains(&u.user_num) && (include_hidden || !u.is_hidden)).collect();
        if assigning {
            if clinics.is_empty() {
                return Ok(with_perm);
            }
            return Ok(with_perm.into_iter().filter(|u| in_clinic.contains(&u.user_num)).collect());
        }
        Ok(with_perm.into_iter().filter(|u| in_verify.contains(&u.user_num)).collect())
    }

    /// FillGrid: GetRowsForGrid for the visible grid, sorted with CompareGridRows.
    fn iv_fill_grid(&mut self, v: &mut IvView) -> Result<()> {
        let f = v.filter.clone();
        let d: Vec<Option<i64>> = f.days.iter().map(|t| days(t)).collect();
        v.rows.clear();
        if d.iter().any(|x| x.is_none()) {
            return Ok(());
        }
        let d: Vec<i64> = d.into_iter().map(|x| x.unwrap()).collect();
        let today = self.today();
        let exclude_no_ins = self.iv_bool("InsVerifyExcludePatVerify")?;
        let exclude_clones = self.iv_bool("ShowFeaturePatientClone")? && self.iv_bool("InsVerifyExcludePatientClones")?;
        let (mut s_start, mut s_end, mut m_start, mut m_end) = (today, today + Duration::days(d[0]), today, today + Duration::days(d[3]));
        let past_due = f.tab == 0 && f.sub == 1;
        if past_due {
            s_start = today - Duration::days(self.iv_pref("InsVerifyDaysFromPastDueAppt")?);
            s_end = today - Duration::days(1);
            m_start = today - Duration::days(self.iv_pref("InsVerifyDaysFromPastDueApptMedicaid")?);
            m_end = today - Duration::days(1);
        }
        let p = IvQuery {
            standard: (s_start, s_end, today - Duration::days(d[1]), today - Duration::days(d[2])),
            medicaid: (m_start, m_end, today - Duration::days(d[4]), today - Duration::days(d[5])),
            clinics: f.clinics.clone(),
            regions: f.regions.clone(),
            status: f.status_filter,
            user: f.user_verify,
            carrier: f.carrier.clone(),
            exclude_no_ins,
            exclude_clones,
            list: match f.tab {
                1 => 1,
                2 => 2,
                _ => 0,
            },
        };
        let objs = self.ins_verify_grid_list(&p)?;
        let status: Vec<(i64, String)> = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0", (DefCat::InsuranceVerificationStatus.0,))?.into_iter().map(|d| (d.def_num, d.item_name)).collect();
        let assign_grid = f.tab != 0;
        let mut rows: Vec<IvRow> = vec![];
        for o in objs {
            if (f.tab == 1 && o.medicaid) || (f.tab == 2 && !o.medicaid) {
                continue;
            }
            rows.push(grid_row(o, &status, &v.users_region, v.clinics_on, assign_grid));
        }
        crate::dotnet_sort::sort_by(&mut rows, |x, y| {
            if x.kind == y.kind && x.clinic == y.clinic && x.next == y.next {
                return culture_cmp(&x.carrier, &y.carrier);
            }
            if x.kind == y.kind && x.clinic == y.clinic {
                return x.next.cmp(&y.next);
            }
            if x.kind == y.kind {
                return culture_cmp(&x.clinic, &y.clinic);
            }
            culture_cmp(&y.kind, &x.kind)
        });
        v.rows = rows;
        Ok(())
    }

    /// InsVerifies.GetVerifyGridList.
    pub fn ins_verify_grid_list(&mut self, p: &IvQuery) -> Result<Vec<IvObj>> {
        let (standard, medicaid) = self.iv_filing_codes()?;
        let mut out = vec![];
        if p.list == 0 || p.list == 1 {
            let sql = self.iv_query(p, p.standard, &standard)?;
            out.extend(self.iv_objects(&sql, false)?);
        }
        if (p.list == 0 || p.list == 2) && !medicaid.is_empty() {
            let sql = self.iv_query(p, p.medicaid, &medicaid)?;
            out.extend(self.iv_objects(&sql, true)?);
        }
        Ok(out)
    }

    /// GetVerifyGridListQuery, as written.
    fn iv_query(&mut self, p: &IvQuery, dates: (NaiveDate, NaiveDate, NaiveDate, NaiveDate), codes: &[i64]) -> Result<String> {
        let (start, end, pat_last, plan_last) = dates;
        let q = |d: NaiveDate| format!("'{}'", d.format("%Y-%m-%d"));
        let regions = |w: &mut String| {
            if !p.regions.contains(&0) && !p.regions.contains(&-1) && !p.regions.is_empty() {
                *w += &format!(" AND clinic.Region IN({}) ", p.regions.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
            }
        };
        let mut where_clinic = String::new();
        let clinic_list = p.clinics.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        if p.clinics.contains(&-1) {
            where_clinic = "AND (clinic.IsInsVerifyExcluded=0 OR clinic.ClinicNum IS NULL) ".into();
            regions(&mut where_clinic);
        } else if p.clinics.contains(&0) {
            where_clinic = "AND clinic.ClinicNum IS NULL ".into();
            if p.clinics.iter().any(|x| *x != 0) {
                where_clinic = format!("AND (clinic.ClinicNum IS NULL OR (clinic.IsInsVerifyExcluded=0 AND clinic.ClinicNum IN({clinic_list}) ");
                regions(&mut where_clinic);
                where_clinic += ")) ";
            }
        } else if !p.clinics.is_empty() {
            where_clinic = format!("AND clinic.IsInsVerifyExcluded=0 AND clinic.ClinicNum IN({clinic_list}) ");
            regions(&mut where_clinic);
        }
        let benefit_year = self.iv_bool("InsVerifyFutureDateBenefitYear")?;
        let enroll_year = self.iv_bool("InsVerifyFutureDatePatEnrollmentYear")?;
        let carrier = crate::appt_lists2::esc(&p.carrier);
        let main = format!(
            "\n\t\t\t\tSELECT insverify.*,\n\t\t\t\tpatient.LName,patient.FName,patient.Preferred,appointment.PatNum,appointment.AptNum,appointment.AptDateTime,patplan.PatPlanNum,insplan.PlanNum,carrier.CarrierName,\n\t\t\t\tCOALESCE(clinic.Abbr,'None') AS ClinicName,appointment.ClinicNum,inssub.InsSubNum,carrier.CarrierNum\n\t\t\t\tFROM appointment \n\t\t\t\tLEFT JOIN clinic ON clinic.ClinicNum=appointment.ClinicNum \n\t\t\t\tINNER JOIN patient ON patient.PatNum=appointment.PatNum \n\t\t\t\tINNER JOIN patplan ON patplan.PatNum=appointment.PatNum \n\t\t\t\tINNER JOIN inssub ON inssub.InsSubNum=patplan.InsSubNum \n\t\t\t\tINNER JOIN insplan ON insplan.PlanNum=inssub.PlanNum \n\t\t\t\t\t{}\n\t\t\t\t\tAND insplan.FilingCode IN({})\n\t\t\t\tINNER JOIN carrier ON carrier.CarrierNum=insplan.CarrierNum \n\t\t\t\t\t{}\n\t\t\t\t{}",
            if p.exclude_no_ins { "AND insplan.HideFromVerifyList=0" } else { "" },
            codes.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","),
            if carrier.is_empty() { String::new() } else { format!("AND carrier.CarrierName LIKE '%{carrier}%'") },
            if p.exclude_clones { format!("LEFT JOIN patientlink ON patientlink.PatNumTo=patient.PatNum AND patientlink.LinkType={} ", PatientLinkType::Clone.0) } else { String::new() }
        );
        let join1 = format!(
            "INNER JOIN insverify ON \n\t\t\t\t\t(insverify.VerifyType=1 \n\t\t\t\t\tAND insverify.FKey=insplan.PlanNum \n\t\t\t\t\tAND (insverify.DateLastVerified<{}\n\t\t\t\t\t\t{}) \n\t\t\t\t\t{}) ",
            q(plan_last),
            if benefit_year {
                "OR (insverify.DateLastVerified<DATE_FORMAT(appointment.AptDateTime,CONCAT('%Y-',LPAD(insplan.MonthRenew,2,'0'),'-01')) \n\t\t\t\t\t\t\tAND DATE_FORMAT(appointment.AptDateTime,CONCAT('%Y-',LPAD(MonthRenew,2,'0'),'-01'))<=DATE(appointment.AptDateTime))"
            } else {
                ""
            },
            if p.exclude_no_ins { "" } else { "AND insplan.HideFromVerifyList=0" }
        );
        let join2 = format!(
            "INNER JOIN insverify ON \n\t\t\t\t\t(insverify.VerifyType=2\n\t\t\t\t\tAND insverify.FKey=patplan.PatPlanNum\n\t\t\t\t\tAND (insverify.DateLastVerified<{}\n\t\t\t\t\t\t{}))\t",
            q(pat_last),
            if enroll_year {
                "OR (insverify.DateLastVerified<DATE_FORMAT(appointment.AptDateTime,CONCAT('%Y-',LPAD(MonthRenew,2,'0'),'-01')) \n\t\t\t\t\t\t\tAND DATE_FORMAT(appointment.AptDateTime,CONCAT('%Y-',LPAD(MonthRenew,2,'0'),'-01'))<=DATE(appointment.AptDateTime))"
            } else {
                ""
            }
        );
        let where_ = format!(
            "\n\t\t\t\tWHERE appointment.AptDateTime BETWEEN DATE({}) AND DATE({}) \n\t\t\t\tAND appointment.AptStatus IN (1,2)\n\t\t\t\t{}\n\t\t\t\t{}\n\t\t\t\t{}\n\t\t\t\t{}",
            q(start),
            q(end + Duration::days(1)),
            if p.user == -1 { String::new() } else { format!("AND insverify.UserNum={}", p.user) },
            if p.status < 1 { String::new() } else { format!("AND insverify.DefNum={}", p.status) },
            if p.exclude_clones { "AND patientlink.PatNumTo IS NULL" } else { "" },
            where_clinic
        );
        let command = format!("{main}{join1}{where_}\n\t\t\t\tUNION ALL\n\t\t\t\t{main}{join2}{where_}");
        Ok(format!("SELECT * FROM ({command}) AS iv GROUP BY PatPlanNum,FKey HAVING MAX(DateLastVerified) ORDER BY AptDateTime"))
    }

    /// TableToListInsVerifyGridObjects.
    fn iv_objects(&mut self, sql: &str, medicaid: bool) -> Result<Vec<IvObj>> {
        let t = self.db.table_text(sql)?;
        let benefit_year = self.iv_bool("InsVerifyFutureDateBenefitYear")?;
        let enroll_year = self.iv_bool("InsVerifyFutureDatePatEnrollmentYear")?;
        let combine = benefit_year == enroll_year;
        let col = |name: &str| t.columns.iter().position(|c| c.name.eq_ignore_ascii_case(name));
        let s = |row: &Vec<Option<Vec<u8>>>, name: &str| -> String { col(name).and_then(|i| row[i].as_ref()).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default() };
        let n = |row: &Vec<Option<Vec<u8>>>, name: &str| -> i64 { s(row, name).trim().parse::<f64>().map(|x| x as i64).unwrap_or(0) };
        let dt = |text: &str| -> NaiveDateTime {
            NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f")
                .or_else(|_| NaiveDate::parse_from_str(text, "%Y-%m-%d").map(|d| d.and_hms_opt(0, 0, 0).unwrap()))
                .unwrap_or(MIN_DATETIME)
        };
        let mut list: Vec<IvObj> = vec![];
        for row in &t.rows {
            let iv = InsVerify {
                ins_verify_num: n(row, "InsVerifyNum"),
                date_last_verified: dt(&s(row, "DateLastVerified")).date(),
                user_num: n(row, "UserNum"),
                verify_type: VerifyTypes(n(row, "VerifyType")),
                f_key: n(row, "FKey"),
                def_num: n(row, "DefNum"),
                date_last_assigned: dt(&s(row, "DateLastAssigned")),
                note: s(row, "Note"),
                date_time_entry: dt(&s(row, "DateTimeEntry")),
                hours_available_for_verification: s(row, "HoursAvailableForVerification").trim().parse().unwrap_or(0.0),
                sec_date_t_edit: dt(&s(row, "SecDateTEdit")),
                ..Default::default()
            };
            let mut name = format!("{}, ", s(row, "LName"));
            let pref = s(row, "Preferred");
            if !pref.is_empty() {
                name += &format!("'{pref}' ");
            }
            name += &s(row, "FName");
            let rec = IvRec {
                iv,
                pat_num: n(row, "PatNum"),
                plan_num: n(row, "PlanNum"),
                pat_plan_num: n(row, "PatPlanNum"),
                clinic_name: s(row, "ClinicName"),
                patient_name: name,
                carrier_name: s(row, "CarrierName"),
                appt: dt(&s(row, "AptDateTime")),
                apt_num: n(row, "AptNum"),
            };
            if rec.iv.verify_type == VerifyTypes::InsuranceBenefit {
                if list.iter().any(|x| x.plan.as_ref().is_some_and(|p| p.plan_num == rec.plan_num)) {
                    continue;
                }
                let pos = list.iter().position(|x| {
                    x.pat.as_ref().is_some_and(|p| p.pat_plan_num == rec.pat_plan_num && p.plan_num == rec.plan_num && p.iv.note == rec.iv.note && p.iv.def_num == rec.iv.def_num) && x.plan.is_none()
                });
                match pos {
                    Some(i) if combine => list[i].plan = Some(rec),
                    _ => list.push(IvObj { pat: None, plan: Some(rec), medicaid }),
                }
                continue;
            }
            if rec.iv.verify_type != VerifyTypes::PatientEnrollment {
                continue;
            }
            if list.iter().any(|x| x.pat.as_ref().is_some_and(|p| p.pat_plan_num == rec.pat_plan_num)) {
                continue;
            }
            let pos = list.iter().position(|x| x.plan.as_ref().is_some_and(|p| p.plan_num == rec.plan_num && p.iv.note == rec.iv.note && p.iv.def_num == rec.iv.def_num) && x.pat.is_none());
            match pos {
                Some(i) if combine => list[i].pat = Some(rec),
                _ => list.push(IvObj { pat: Some(rec), plan: None, medicaid }),
            }
        }
        Ok(list)
    }

    /// FillDisplayInfo for the row chosen.
    pub fn ins_verify_detail(&mut self, o: &IvObj) -> Result<IvDetail> {
        let mut d = IvDetail::default();
        let Some(pp) = self.db.select_one::<PatPlan>(o.pat_plan_num())? else { return Ok(d) };
        let sub = self.db.select_one::<InsSub>(pp.ins_sub_num)?.unwrap_or_default();
        d.subscriber_id = sub.subscriber_id.clone();
        if let Some(p) = self.db.select_one::<Patient>(sub.subscriber)? {
            d.subscriber = name_fl(&p.l_name, &p.f_name, &p.preferred, &p.middle_i);
            d.subscriber_birthdate = short_date_raw(p.birthdate);
            d.subscriber_ssn = p.ssn.clone();
        }
        if let Some(plan) = self.db.select_one::<InsPlan>(sub.plan_num)? {
            d.group_name = plan.group_name.clone();
            d.group_num = plan.group_num.clone();
            d.plan_note = plan.plan_note.clone();
            if let Some(e) = self.db.select_one::<Employer>(plan.employer_num)? {
                d.employer = e.emp_name;
            }
            if let Some(c) = self.db.select_one::<Carrier>(plan.carrier_num)? {
                d.carrier = c.carrier_name;
                d.carrier_phone = c.phone;
            }
        }
        d.pat_birthdate = self.db.select_one::<Patient>(o.pat_num())?.map(|p| short_date_raw(p.birthdate)).unwrap_or_default();
        d.note = if o.only_ins() { o.plan.as_ref().map(|p| p.iv.note.clone()) } else { o.pat.as_ref().map(|p| p.iv.note.clone()) }.unwrap_or_default();
        Ok(d)
    }

    /// InsVerifies.Update: every column but the entry time (the note cleaned as POut.StringNote does).
    fn iv_update(&mut self, iv: &InsVerify) -> Result<()> {
        self.db.execute(
            &format!(
                "UPDATE insverify SET DateLastVerified = '{}', UserNum = {}, VerifyType = {}, FKey = {}, DefNum = {}, DateLastAssigned = '{}', Note = ?, \
                 HoursAvailableForVerification = {} WHERE InsVerifyNum = {}",
                iv.date_last_verified.format("%Y-%m-%d"),
                iv.user_num,
                iv.verify_type.0,
                iv.f_key,
                iv.def_num,
                iv.date_last_assigned.format("%Y-%m-%d"),
                fmt_f(iv.hours_available_for_verification),
                iv.ins_verify_num
            ),
            (string_note(&iv.note),),
        )?;
        Ok(())
    }

    /// OnVerify after its question: the time available, today as the verified date, the history row and the reset.
    pub fn ins_verify_verify(&mut self, v: &mut IvView, o: &IvObj, what: PlanToVerify) -> Result<()> {
        if (what == PlanToVerify::Both && !o.both()) || (what == PlanToVerify::PatientEligibility && o.pat.is_none()) || (what == PlanToVerify::InsuranceBenefits && o.plan.is_none()) {
            return fail("Something went wrong with your selection.  Click on the refresh button and try again.");
        }
        let f = &v.filter;
        let base = if o.medicaid { 3 } else { 0 };
        let sched = days(&f.days[base]).unwrap_or(0);
        let enroll = days(&f.days[base + 1]).unwrap_or(0);
        let benefit = days(&f.days[base + 2]).unwrap_or(0);
        let today = self.today();
        if matches!(what, PlanToVerify::Both | PlanToVerify::PatientEligibility) {
            let mut r = o.pat.clone().unwrap();
            // 24.3 passes the enrollment days as the benefit days and the benefit days as the enrollment days.
            self.iv_time_available(&mut r, PlanToVerify::PatientEligibility, sched, enroll, benefit)?;
            r.iv.date_last_verified = today;
            self.iv_insert_hist(&mut r)?;
        }
        if matches!(what, PlanToVerify::Both | PlanToVerify::InsuranceBenefits) {
            let mut r = o.plan.clone().unwrap();
            self.iv_time_available(&mut r, PlanToVerify::InsuranceBenefits, sched, enroll, benefit)?;
            r.iv.date_last_verified = today;
            self.iv_insert_hist(&mut r)?;
        }
        self.ins_verify_fill(v)
    }

    /// The text of OnVerify's question.
    pub fn ins_verify_question(what: PlanToVerify) -> String {
        let t = match what {
            PlanToVerify::Both => "patient eligibility and insurance benefits",
            PlanToVerify::PatientEligibility => "patient eligibility",
            PlanToVerify::InsuranceBenefits => "insurance benefits",
        };
        format!("Are you sure you want to verify the selected {t}?")
    }

    /// InsVerifies.SetTimeAvailableForVerify (its parameters in 24.3's order: scheduled, benefit, enrollment days).
    fn iv_time_available(&mut self, r: &mut IvRec, what: PlanToVerify, sched: i64, benefit_days: i64, enroll_days: i64) -> Result<()> {
        let appt = r.appt;
        let until = appt - Duration::days(sched);
        let mut hist = self.db.select::<HistAppointment>("WHERE AptNum = ?", (r.apt_num,))?;
        hist.retain(|h| h.apt_date_time.date() == appt.date() && h.apt_status == ApptStatus::Scheduled);
        hist.sort_by_key(|h| h.apt_date_time);
        let latest = match hist.first() {
            Some(h) => h.hist_date_t_stamp,
            None => self.db.select_one::<Appointment>(r.apt_num)?.map_or(MIN_DATETIME, |a| a.sec_date_t_entry),
        };
        let add = if what == PlanToVerify::InsuranceBenefits { benefit_days } else { enroll_days };
        let reverify = if r.iv.date_last_verified == MIN_DATE { r.iv.date_time_entry } else { r.iv.date_last_verified.and_hms_opt(0, 0, 0).unwrap() + Duration::days(add) };
        let mut renewal = NaiveDate::from_ymd_opt(9999, 12, 31).unwrap().and_hms_opt(23, 59, 59).unwrap();
        if self.iv_bool("InsVerifyFutureDateBenefitYear")? || self.iv_bool("InsVerifyFutureDatePatEnrollmentYear")? {
            let month = self.db.select_one::<InsPlan>(r.plan_num)?.map_or(0, |p| p.month_renew as u32).max(1);
            let year = chrono::Local::now().year();
            let d = |y: i32| NaiveDate::from_ymd_opt(y, month, 1).unwrap().and_hms_opt(0, 0, 0).unwrap();
            let (old, mid, new) = (d(year - 1), d(year), d(year + 1));
            renewal = if mid > appt { old } else if new > appt { mid } else { new };
        }
        // VerifyDateCalulation.
        let first_needed = reverify.min(renewal);
        let show = latest.max(first_needed);
        let able = until.max(show);
        r.iv.hours_available_for_verification = (appt - able).num_milliseconds() as f64 / 3_600_000.0;
        Ok(())
    }

    /// InsVerifyHists.InsertFromInsVerify.
    fn iv_insert_hist(&mut self, r: &mut IvRec) -> Result<()> {
        let future_benefit = self.iv_bool("InsVerifyFutureDateBenefitYear")? && r.iv.verify_type == VerifyTypes::InsuranceBenefit;
        let future_enroll = self.iv_bool("InsVerifyFutureDatePatEnrollmentYear")? && r.iv.verify_type == VerifyTypes::PatientEnrollment;
        if r.appt > MIN_DATETIME && (future_benefit || future_enroll) {
            r.iv.date_last_verified = r.appt.date();
        }
        let iv = &r.iv;
        self.db.execute(
            &format!(
                "INSERT INTO insverifyhist (VerifyUserNum,InsVerifyNum,DateLastVerified,UserNum,VerifyType,FKey,DefNum,Note,DateLastAssigned,DateTimeEntry,HoursAvailableForVerification) \
                 VALUES({},{},'{}',{},{},{},{},?,'{}','{}',{})",
                self.user.user_num,
                iv.ins_verify_num,
                iv.date_last_verified.format("%Y-%m-%d"),
                iv.user_num,
                iv.verify_type.0,
                iv.f_key,
                iv.def_num,
                iv.date_last_assigned.format("%Y-%m-%d"),
                iv.date_time_entry.format("%Y-%m-%d %H:%M:%S"),
                fmt_f(iv.hours_available_for_verification)
            ),
            (string_note(&iv.note),),
        )?;
        r.iv.user_num = 0;
        r.iv.def_num = 0;
        r.iv.note = String::new();
        r.iv.date_last_assigned = MIN_DATETIME;
        let iv = r.iv.clone();
        self.iv_update(&iv)
    }

    /// butAssignUser_Click (after its question when unassigning): the user, the tab's note and today on each side.
    pub fn ins_verify_assign(&mut self, v: &mut IvView, rows: &[usize]) -> Result<()> {
        if v.filter.tab == 0 {
            return Ok(());
        }
        if rows.is_empty() {
            return fail("Please select an insurance to assign.");
        }
        let note = if v.filter.tab == 1 { v.filter.note_standard.clone() } else { v.filter.note_medicaid.clone() };
        let today = self.today().and_hms_opt(0, 0, 0).unwrap();
        let user = v.filter.user_assign;
        for i in rows {
            let Some(row) = v.rows.get(*i).cloned() else { continue };
            for r in [row.obj.pat, row.obj.plan].into_iter().flatten() {
                let mut iv = r.iv.clone();
                iv.user_num = user;
                iv.note = note.clone();
                iv.date_last_assigned = today;
                self.iv_update(&iv)?;
            }
        }
        self.ins_verify_fill(v)
    }

    /// SetStatus: the status (and the note, when the note box was OK'd) on the verification row chosen or the assign
    /// rows selected, with today as the status date.
    pub fn ins_verify_set_status(&mut self, v: &mut IvView, rows: &[usize], def: i64, note: Option<String>) -> Result<()> {
        let today = self.today().and_hms_opt(0, 0, 0).unwrap();
        let rows: Vec<usize> = if v.filter.tab == 0 { rows.iter().take(1).copied().collect() } else { rows.to_vec() };
        for i in rows {
            let Some(row) = v.rows.get(i).cloned() else { continue };
            for r in [row.obj.pat, row.obj.plan].into_iter().flatten() {
                let mut iv = r.iv.clone();
                iv.def_num = def;
                if let Some(n) = &note {
                    iv.note = n.clone();
                }
                iv.date_last_assigned = today;
                self.iv_update(&iv)?;
            }
        }
        self.ins_verify_fill(v)
    }

    /// The right-click Assign to User: that user and today on the row chosen (or the assign rows selected).
    pub fn ins_verify_assign_to(&mut self, v: &mut IvView, rows: &[usize], user: i64) -> Result<()> {
        let today = self.today().and_hms_opt(0, 0, 0).unwrap();
        let rows: Vec<usize> = if v.filter.tab == 0 { rows.iter().take(1).copied().collect() } else { rows.to_vec() };
        for i in rows {
            let Some(row) = v.rows.get(i).cloned() else { continue };
            for r in [row.obj.pat, row.obj.plan].into_iter().flatten() {
                let mut iv = r.iv.clone();
                iv.user_num = user;
                iv.date_last_assigned = today;
                self.iv_update(&iv)?;
            }
        }
        self.ins_verify_fill(v)
    }

    /// tabControl1_Selected: the assign tabs filter on Unassigned, the verification tab gets its user back.
    pub fn ins_verify_tab(&mut self, v: &mut IvView, tab: usize) -> Result<()> {
        v.filter.tab = tab;
        if tab != 0 {
            if v.filter.user_verify != 0 {
                v.filter.user_verify_saved = v.filter.user_verify;
                v.filter.user_verify = 0;
            }
        } else if v.filter.user_verify == 0 {
            v.filter.user_verify = v.filter.user_verify_saved;
        }
        self.ins_verify_fill(v)
    }
}

/// The list query's settings (GetVerifyGridList's parameters).
#[derive(Clone, Debug, Default)]
pub struct IvQuery {
    /// (start, end, patient eligibility last verified before, plan benefits last verified before).
    pub standard: (NaiveDate, NaiveDate, NaiveDate, NaiveDate),
    pub medicaid: (NaiveDate, NaiveDate, NaiveDate, NaiveDate),
    pub clinics: Vec<i64>,
    pub regions: Vec<i64>,
    pub status: i64,
    pub user: i64,
    pub carrier: String,
    pub exclude_no_ins: bool,
    pub exclude_clones: bool,
    /// 0 Both, 1 Standard, 2 Medicaid.
    pub list: usize,
}

/// POut.Double: two decimals, halves away from zero.
fn fmt_f(x: f64) -> String {
    format!("{:.2}", (x * 100.0).round() / 100.0)
}

/// POut.StringNote's cleaning for a note column.
fn string_note(s: &str) -> String {
    s.chars().filter(|c| *c == '\r' || *c == '\n' || *c == '\t' || !c.is_control()).collect()
}

/// InsVerifyGridRow and VerifyRowToODGridRow.
fn grid_row(o: IvObj, status: &[(i64, String)], users: &[Userod], clinics_on: bool, assign_grid: bool) -> IvRow {
    let st = |def: i64| status.iter().find(|s| s.0 == def).map(|s| s.1.clone()).unwrap_or_default();
    let who = |num: i64| -> String {
        match users.iter().find(|u| u.user_num == num) {
            Some(u) if u.is_hidden => format!("{} (hidden)", u.user_name),
            Some(u) => u.user_name.clone(),
            None => String::new(),
        }
    };
    let (kind, rec, last_verified, status_name, assigned, who_) = if o.both() {
        let (p, i) = (o.pat.as_ref().unwrap(), o.plan.as_ref().unwrap());
        let lv = if p.iv.date_last_verified <= i.iv.date_last_verified { p.iv.date_last_verified } else { i.iv.date_last_verified };
        let la = if p.iv.date_last_assigned >= i.iv.date_last_assigned { p.iv.date_last_assigned } else { i.iv.date_last_assigned };
        ("Pat/Ins", p.clone(), lv, st(p.iv.def_num), la, who(p.iv.user_num))
    } else if o.only_pat() {
        let p = o.pat.as_ref().unwrap();
        ("Pat", p.clone(), p.iv.date_last_verified, st(p.iv.def_num), p.iv.date_last_assigned, who(p.iv.user_num))
    } else {
        let i = o.plan.as_ref().unwrap();
        ("Ins", i.clone(), i.iv.date_last_verified, st(i.iv.def_num), i.iv.date_last_assigned, who(i.iv.user_num))
    };
    let mut cells = vec![kind.to_string()];
    if clinics_on {
        cells.push(rec.clinic_name.clone());
    }
    cells.push(rec.patient_name.clone());
    cells.push(format!("{} {}", short_date_raw(rec.appt.date()), short_time(rec.appt)));
    cells.push(rec.carrier_name.clone());
    cells.push(short_date_raw(last_verified));
    cells.push(status_name);
    if !assign_grid {
        cells.push(short_date_raw(assigned.date()));
    }
    cells.push(who_);
    IvRow { kind: kind.into(), clinic: rec.clinic_name.clone(), next: rec.appt, carrier: rec.carrier_name.clone(), obj: o, cells }
}

/// FormInsVerificationSetup's boxes.
#[derive(Clone, Debug, Default)]
pub struct IvSetup {
    /// Standard: benefit eligibility, patient enrollment, scheduled appointment, past due; then Medicaid's four.
    pub days: [String; 8],
    pub current_user: bool,
    pub exclude_pat_verify: bool,
    pub future_benefit_year: bool,
    pub future_enrollment_year: bool,
    /// Shown only with ShowFeaturePatientClone.
    pub clones: Option<bool>,
    /// The filing codes: (num, description, chosen).
    pub filing_codes: Vec<(i64, String, bool)>,
}

const IV_SETUP_DAYS: [(&str, &str); 8] = [
    ("InsVerifyBenefitEligibilityDays", "standard insurance benefit eligibility"),
    ("InsVerifyPatientEnrollmentDays", "standard patient enrollment"),
    ("InsVerifyAppointmentScheduledDays", "standard scheduled appointments"),
    ("InsVerifyDaysFromPastDueAppt", "standard appointment days past due"),
    ("InsVerifyBenefitEligibilityDaysMedicaid", "medicaid insurance benefit eligibility"),
    ("InsVerifyPatientEnrollmentDaysMedicaid", "medicaid patient enrollment"),
    ("InsVerifyAppointmentScheduledDaysMedicaid", "medicaid scheduled appointments"),
    ("InsVerifyDaysFromPastDueApptMedicaid", "medicaid appointment days past due"),
];

impl Session {
    pub fn ins_verify_setup_open(&mut self) -> Result<IvSetup> {
        let mut v = IvSetup::default();
        for (i, (p, _)) in IV_SETUP_DAYS.iter().enumerate() {
            v.days[i] = self.iv_pref(p)?.to_string();
        }
        v.current_user = self.iv_bool("InsVerifyDefaultToCurrentUser")?;
        v.exclude_pat_verify = self.iv_bool("InsVerifyExcludePatVerify")?;
        v.future_benefit_year = self.iv_bool("InsVerifyFutureDateBenefitYear")?;
        v.future_enrollment_year = self.iv_bool("InsVerifyFutureDatePatEnrollmentYear")?;
        let chosen: Vec<i64> = self.db.pref("InsVerifyMedicaidFilingCodes")?.unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(|s| s.trim().parse().unwrap_or(0)).collect();
        v.filing_codes = self
            .db
            .rows_text("SELECT InsFilingCodeNum,Descript FROM insfilingcode ORDER BY ItemOrder")?
            .iter()
            .map(|r| (r[0].as_i64(), r[1].as_str().to_string(), chosen.contains(&r[0].as_i64())))
            .collect();
        if self.iv_bool("ShowFeaturePatientClone")? {
            v.clones = Some(self.iv_bool("InsVerifyExcludePatientClones")?);
        }
        Ok(v)
    }

    /// butSave_Click: each box a whole number (ValidNum 0 to 99999, past due from 1), then the preferences; the Prefs signal on close
    /// when any changed.
    pub fn ins_verify_setup_save(&mut self, v: &IvSetup) -> Result<()> {
        let mut nums = [0i64; 8];
        for (i, (_, what)) in IV_SETUP_DAYS.iter().enumerate() {
            match days_min(&v.days[i], if i % 4 == 3 { 1 } else { 0 }) {
                Some(n) => nums[i] = n,
                None => return fail(format!("The number entered for {what} was not a valid number.  Please enter a valid number to continue.")),
            }
        }
        let mut changed = false;
        for (i, (p, _)) in IV_SETUP_DAYS.iter().enumerate() {
            changed |= crate::setup_misc::pref_update(self, p, &nums[i].to_string())?;
        }
        let codes = v.filing_codes.iter().filter(|c| c.2).map(|c| c.0.to_string()).collect::<Vec<_>>().join(",");
        changed |= crate::setup_misc::pref_update(self, "InsVerifyMedicaidFilingCodes", &codes)?;
        let b = |x: bool| if x { "1" } else { "0" };
        changed |= crate::setup_misc::pref_update(self, "InsVerifyExcludePatVerify", b(v.exclude_pat_verify))?;
        changed |= crate::setup_misc::pref_update(self, "InsVerifyFutureDateBenefitYear", b(v.future_benefit_year))?;
        changed |= crate::setup_misc::pref_update(self, "InsVerifyFutureDatePatEnrollmentYear", b(v.future_enrollment_year))?;
        // The hidden box keeps its unchecked state, so saving without the feature writes 0.
        changed |= crate::setup_misc::pref_update(self, "InsVerifyExcludePatientClones", b(v.clones.unwrap_or(false)))?;
        changed |= crate::setup_misc::pref_update(self, "InsVerifyDefaultToCurrentUser", b(v.current_user))?;
        if changed {
            self.prefs_signal_type(InvalidType::Prefs)?;
        }
        Ok(())
    }
}
