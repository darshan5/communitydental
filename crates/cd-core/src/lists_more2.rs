//! Lists > Sites (FrmSites / FrmSiteEdit), Pharmacies (FormPharmacies / FormPharmacyEdit) and Lab Cases
//! (FormLabCases), and the File menu's User Password (SecurityL.ChangePassword / FormUserPassword) and User Settings
//! (FrmUserSetting), with 24.3's queries, checks, messages and signals.
use crate::format::{short_date_raw, short_time};
use crate::grid::{cells, Grid};
use crate::{fail, Result, Session};
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime};

fn signal(s: &mut Session, t: InvalidType) -> Result<()> {
    let mut sig = Signalod { i_type: t, f_key_type: "Undefined".into(), ..Default::default() };
    s.db.insert(&mut sig)?;
    Ok(())
}

/// One row of FormLabCases' table (LabCases.Refresh).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabCaseRow {
    pub lab_case_num: i64,
    pub apt_num: i64,
    /// The appointment's status name ("" for an unattached case).
    pub apt_status: String,
    pub apt_date_time: NaiveDateTime,
    pub clinic_num: i64,
    pub op_num: i64,
    /// The grid's cells: Appt Date Time, Appt Status, Procedures, Patient, Status, Lab, Lab Phone, Instructions.
    pub cells: Vec<String>,
}

/// FormLabCases' filters.
#[derive(Clone, Debug)]
pub struct LabCaseFilter {
    pub date_from: String,
    pub date_to: String,
    pub show_completed: bool,
    pub show_unattached: bool,
    /// comboClinic: "All", or one clinic.
    pub clinic_all: bool,
    pub clinic_num: i64,
}

/// The status text of a lab case from its dates (LabCases.Refresh).
fn lab_status(checked: NaiveDateTime, recd: NaiveDateTime, sent: NaiveDateTime) -> &'static str {
    if checked.year() > 1880 {
        "Quality Checked"
    } else if recd.year() > 1880 {
        "Received"
    } else if sent.year() > 1880 {
        "Sent"
    } else {
        "Not Sent"
    }
}

/// PatientLogic.GetNameLF (not Patients.GetNameLF): "LName, FName M", with 'Preferred' before the first name.
fn logic_name_lf(l: &str, f: &str, preferred: &str, middle: &str) -> String {
    if l.is_empty() {
        return String::new();
    }
    if preferred.is_empty() {
        format!("{l}, {f} {middle}")
    } else {
        format!("{l}, '{preferred}' {f} {middle}")
    }
}

fn dt(v: &cd_model::table::Val) -> NaiveDateTime {
    match v {
        cd_model::table::Val::Str(t) => NaiveDateTime::parse_from_str(t.trim(), "%Y-%m-%d %H:%M:%S")
            .ok()
            .or_else(|| NaiveDate::parse_from_str(t.trim(), "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)))
            .unwrap_or(cd_model::table::MIN_DATETIME),
        _ => v.as_date_time(),
    }
}

/// FrmUserSetting's boxes.
#[derive(Clone, Debug, Default)]
pub struct UserSettings {
    pub log_off_minutes: String,
    pub suppress_message: bool,
    pub diff_chart_color: bool,
    suppress_pref: Option<i64>,
    chart_pref: Option<i64>,
}

impl Session {
    // ---- Sites ----

    /// Lists > Sites: the Setup permission first.
    pub fn sites_open_check(&mut self) -> Result<()> {
        self.require(EnumPermType::Setup)
    }

    /// Sites.GetDeepCopy (SELECT * FROM site ORDER BY Description).
    pub fn sites(&mut self) -> Result<Vec<Site>> {
        Ok(self.db.query_text::<Site>("SELECT * FROM site ORDER BY Description")?)
    }

    /// FrmSites.FillGrid: Description 220, PlaceOfService 142, Note (the rest).
    pub fn sites_grid(list: &[Site]) -> Grid {
        let mut g = Grid::new("Sites", &[("Description", 220.0), ("PlaceOfService", 142.0), ("Note", 90.0)]);
        for x in list {
            g.add(cells([x.description.as_str(), x.place_service.name(), x.note.as_str()])).key = x.site_num;
        }
        g
    }

    /// FrmSiteEdit's Save.
    pub fn site_save(&mut self, site: &mut Site) -> Result<()> {
        if site.description.is_empty() {
            return fail("Description cannot be blank.");
        }
        if site.site_num == 0 {
            self.db.insert(site)?;
        } else {
            let old = self.db.select_one::<Site>(site.site_num)?.unwrap_or_default();
            self.db.update(&*site, &old)?;
        }
        Ok(())
    }

    /// Sites.DeleteObject (after "Delete Site?"): refused while patients use it.
    pub fn site_delete(&mut self, site_num: i64) -> Result<()> {
        let rows = self.db.rows_text(&format!("SELECT LName,FName FROM patient WHERE SiteNum={site_num}"))?;
        if !rows.is_empty() {
            let pats = rows.iter().map(|r| format!("{} {}", r[1].as_str(), r[0].as_str())).collect::<Vec<_>>().join(", ");
            return fail(format!("Site is already in use by patient(s). Not allowed to delete. {pats}"));
        }
        self.db.execute("DELETE FROM site WHERE SiteNum = ?", (site_num,))?;
        Ok(())
    }

    /// Closing FrmSites: the Sites signal when anything changed, then the "Sites" Setup log entry.
    pub fn sites_close(&mut self, changed: bool) -> Result<()> {
        if changed {
            signal(self, InvalidType::Sites)?;
        }
        let user = self.user.clone();
        crate::security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Sites", 0)
    }

    // ---- Pharmacies ----

    /// Pharmacies.GetDeepCopy (SELECT * FROM pharmacy ORDER BY StoreName).
    pub fn pharmacies(&mut self) -> Result<Vec<Pharmacy>> {
        Ok(self.db.query_text::<Pharmacy>("SELECT * FROM pharmacy ORDER BY StoreName")?)
    }

    /// FormPharmacies.FillGrid: Store Name 130, Phone 90, Fax 90, Address 120, City 90, Clinics 115 (clinics on),
    /// Note 100.
    pub fn pharmacies_grid(&mut self, list: &[Pharmacy]) -> Result<Grid> {
        let on = crate::clinics::enabled(&mut self.db)?;
        let mut cols = vec![("Store Name", 130.0), ("Phone", 90.0), ("Fax", 90.0), ("Address", 120.0), ("City", 90.0)];
        if on {
            cols.push(("Clinics", 115.0));
        }
        cols.push(("Note", 100.0));
        let links = if on && !list.is_empty() {
            let nums = list.iter().map(|p| p.pharmacy_num.to_string()).collect::<Vec<_>>().join(",");
            self.db.select::<PharmClinic>(&format!("WHERE PharmacyNum IN ({nums})"), ())?
        } else {
            vec![]
        };
        let clinics = if on { crate::clinics::all(&mut self.db)? } else { vec![] };
        let mut g = Grid::new("Pharmacies", &cols);
        for p in list {
            let mut address = p.address.clone();
            if !p.address2.is_empty() {
                address += &format!("\r\n{}", p.address2);
            }
            let mut c = vec![p.store_name.clone(), p.phone.clone(), p.fax.clone(), address, p.city.clone()];
            if on {
                // Clinics.GetClinics: in the clinic list's order.
                let mine: Vec<i64> = links.iter().filter(|l| l.pharmacy_num == p.pharmacy_num).map(|l| l.clinic_num).collect();
                c.push(clinics.iter().filter(|x| mine.contains(&x.clinic_num)).map(|x| x.abbr.clone()).collect::<Vec<_>>().join(","));
            }
            c.push(p.note.clone());
            g.add(cells(c)).key = p.pharmacy_num;
        }
        Ok(g)
    }

    /// FormPharmacyEdit's clinic links (PharmClinics.GetPharmClinicsForPharmacy).
    pub fn pharmacy_clinics(&mut self, pharmacy_num: i64) -> Result<Vec<PharmClinic>> {
        Ok(self.db.select::<PharmClinic>("WHERE PharmacyNum = ?", (pharmacy_num,))?)
    }

    /// FormPharmacyEdit's Save: the checks, insert or update, then the clinic links synced (only the clinics the
    /// window showed, `shown`, are touched).
    pub fn pharmacy_save(&mut self, p: &mut Pharmacy, clinics: &[i64], shown: &[i64]) -> Result<()> {
        if p.store_name.is_empty() {
            return fail("Store name cannot be blank.");
        }
        if !p.phone.is_empty() && crate::patient_add::exact_ten(&p.phone).is_empty() {
            return fail("Phone number must be in a 10-digit format.");
        }
        if !p.fax.is_empty() && crate::patient_add::exact_ten(&p.fax).is_empty() {
            return fail("Fax number must be in a 10-digit format.");
        }
        p.pharm_id = String::new();
        let old_links: Vec<PharmClinic> = self.pharmacy_clinics(p.pharmacy_num)?.into_iter().filter(|l| shown.contains(&l.clinic_num)).collect();
        if p.pharmacy_num == 0 {
            self.db.insert(p)?;
        } else {
            let old = self.db.select_one::<Pharmacy>(p.pharmacy_num)?.unwrap_or_default();
            self.db.update(&*p, &old)?;
        }
        // PharmClinics.Sync: new links inserted, dropped ones deleted.
        for c in clinics {
            if !old_links.iter().any(|l| l.clinic_num == *c) {
                let mut l = PharmClinic { pharmacy_num: p.pharmacy_num, clinic_num: *c, ..Default::default() };
                self.db.insert(&mut l)?;
            }
        }
        for l in old_links.iter().filter(|l| !clinics.contains(&l.clinic_num)) {
            self.db.execute("DELETE FROM pharmclinic WHERE PharmClinicNum = ?", (l.pharm_clinic_num,))?;
        }
        Ok(())
    }

    /// FormPharmacyEdit's Delete (after "Delete this Pharmacy?").
    pub fn pharmacy_delete(&mut self, pharmacy_num: i64) -> Result<()> {
        self.db.execute("DELETE FROM pharmacy WHERE PharmacyNum = ?", (pharmacy_num,))?;
        Ok(())
    }

    /// Closing FormPharmacies: the Pharmacies signal when anything changed.
    pub fn pharmacies_close(&mut self, changed: bool) -> Result<()> {
        if changed {
            signal(self, InvalidType::Pharmacies)?;
        }
        Ok(())
    }

    // ---- Lab Cases ----

    /// LabCases.Refresh: the cases on appointments in the date range (blank from: the beginning; blank to: 1/1/2100),
    /// completed ones only with Show Completed, then the unattached ones with Show Unattached, ordered by
    /// appointment time (unattached first).
    pub fn lab_cases_table(&mut self, from: NaiveDate, to: NaiveDate, show_completed: bool, show_unattached: bool) -> Result<Vec<LabCaseRow>> {
        let mut sql = format!(
            "SELECT COALESCE(appointment.AptStatus,ap1.AptStatus) AptStatus, COALESCE(appointment.AptDateTime, ap1.AptDateTime) AS AptDateTime,\
             COALESCE(appointment.AptNum, ap1.AptNum) AS AptNum, COALESCE(appointment.ClinicNum, ap1.ClinicNum) as ClinicNum, COALESCE(appointment.Op, ap1.Op) AS Op, DateTimeChecked,\
             DateTimeRecd,DateTimeSent, LabCaseNum, laboratory.Description, LName, FName, Preferred, MiddleI, Phone,\
             COALESCE(appointment.ProcDescript,ap1.ProcDescript) AS ProcDescript, Instructions \
             FROM labcase \
             LEFT JOIN appointment ap1 ON labcase.AptNum=0 AND labcase.PlannedAptNum=ap1.AptNum \
             LEFT JOIN appointment ON labcase.AptNum > 0 AND labcase.AptNum=appointment.AptNum \
             LEFT JOIN patient ON labcase.PatNum=patient.PatNum \
             LEFT JOIN laboratory ON labcase.LaboratoryNum=laboratory.LaboratoryNum \
             WHERE COALESCE(appointment.AptDateTime,ap1.AptDateTime)BETWEEN DATE('{}') AND DATE('{}') ",
            from.format("%Y-%m-%d"),
            (to + chrono::Duration::days(1)).format("%Y-%m-%d")
        );
        if !show_completed {
            sql += &format!(
                " AND COALESCE(appointment.AptStatus,ap1.AptStatus) IN ({},{},{},{},{}) ",
                ApptStatus::Broken.0,
                ApptStatus::Planned.0,
                ApptStatus::None.0,
                ApptStatus::Scheduled.0,
                ApptStatus::UnschedList.0
            );
        }
        let mut out = vec![];
        for r in self.db.rows_text(&sql)? {
            let status = ApptStatus(r[0].as_i64());
            let when = dt(&r[1]);
            let date = short_date_raw(when.date());
            let shown = if status != ApptStatus::Planned { format!("{date} {}", short_time(when)) } else { date };
            out.push(LabCaseRow {
                lab_case_num: r[8].as_i64(),
                apt_num: r[2].as_i64(),
                apt_status: status.name().to_string(),
                apt_date_time: when,
                clinic_num: r[3].as_i64(),
                op_num: r[4].as_i64(),
                cells: vec![
                    shown,
                    status.name().to_string(),
                    r[15].as_str().to_string(),
                    logic_name_lf(&r[10].as_str(), &r[11].as_str(), &r[12].as_str(), &r[13].as_str()),
                    lab_status(dt(&r[5]), dt(&r[6]), dt(&r[7])).into(),
                    r[9].as_str().to_string(),
                    r[14].as_str().to_string(),
                    r[16].as_str().to_string(),
                ],
            });
        }
        if show_unattached {
            let sql = "SELECT DateTimeChecked,DateTimeRecd,DateTimeSent,LabCaseNum,laboratory.Description,LName,FName,Preferred,MiddleI,Phone,Instructions \
                       FROM labcase LEFT JOIN patient ON labcase.PatNum=patient.PatNum LEFT JOIN laboratory ON labcase.LaboratoryNum=laboratory.LaboratoryNum \
                       WHERE AptNum=0 AND PlannedAptNum=0 ";
            for r in self.db.rows_text(sql)? {
                out.push(LabCaseRow {
                    lab_case_num: r[3].as_i64(),
                    apt_num: 0,
                    apt_status: String::new(),
                    apt_date_time: cd_model::table::MIN_DATETIME,
                    clinic_num: 0,
                    op_num: 0,
                    cells: vec![
                        String::new(),
                        String::new(),
                        String::new(),
                        logic_name_lf(&r[5].as_str(), &r[6].as_str(), &r[7].as_str(), &r[8].as_str()),
                        lab_status(dt(&r[0]), dt(&r[1]), dt(&r[2])).into(),
                        r[4].as_str().to_string(),
                        r[9].as_str().to_string(),
                        r[10].as_str().to_string(),
                    ],
                });
            }
        }
        // OrderBy AptDateTime: stable.
        out.sort_by_key(|x| x.apt_date_time);
        Ok(out)
    }

    /// FormLabCases.FillGrid: the table for the filters, then the clinic filter (clinics on, not "All" for an
    /// unrestricted user: attached cases on another clinic's operatory are left out, unless a planned appointment
    /// of the chosen clinic). None while a date box is invalid (the grid is left as it was).
    pub fn lab_cases_rows(&mut self, f: &LabCaseFilter) -> Result<Option<Vec<LabCaseRow>>> {
        let valid = |t: &str| t.trim().is_empty() || crate::format::parse_short_date(t).is_some();
        // 24.3 checks textDateFrom twice (never textDateTo); an unreadable To date reads as the beginning.
        if !valid(&f.date_from) {
            return Ok(None);
        }
        let from = crate::format::parse_short_date(&f.date_from).unwrap_or(cd_model::table::MIN_DATE);
        let to = if f.date_to.trim().is_empty() { NaiveDate::from_ymd_opt(2100, 1, 1).unwrap() } else { crate::format::parse_short_date(&f.date_to).unwrap_or(cd_model::table::MIN_DATE) };
        let table = self.lab_cases_table(from, to, f.show_completed, f.show_unattached)?;
        let on = crate::clinics::enabled(&mut self.db)?;
        let selected: Vec<i64> = if f.clinic_all {
            let user = self.user.clone();
            crate::clinics::for_user(&mut self.db, &user, false)?.iter().map(|c| c.clinic_num).collect()
        } else {
            vec![f.clinic_num]
        };
        let ops: Option<Vec<i64>> = if f.clinic_all && !self.user.clinic_is_restricted {
            None
        } else {
            let mut v = vec![];
            for c in &selected {
                v.extend(self.db.select::<Operatory>("WHERE ClinicNum = ? AND IsHidden = 0", (*c,))?.into_iter().map(|o| o.operatory_num));
            }
            Some(v)
        };
        Ok(Some(
            table
                .into_iter()
                .filter(|r| {
                    let Some(ops) = &ops else { return true };
                    !(on && r.apt_num != 0 && !ops.contains(&r.op_num) && (r.apt_status != "Planned" || !selected.contains(&r.clinic_num)))
                })
                .collect(),
        ))
    }

    /// Go To Appointment's checks: the appointment to go to.
    pub fn lab_case_go_to(&mut self, row: Option<&LabCaseRow>) -> Result<i64> {
        let Some(row) = row else { return fail("Please select a lab case first.") };
        if row.apt_num == 0 {
            return fail("There are no appointments for unattached lab cases.");
        }
        let appt = self.db.select_one::<Appointment>(row.apt_num)?.unwrap_or_default();
        if appt.apt_status == ApptStatus::UnschedList {
            return fail("Cannot go to an unscheduled appointment");
        }
        Ok(appt.apt_num)
    }

    pub fn lab_cases_grid(rows: &[LabCaseRow]) -> Grid {
        let mut g = Grid::new(
            "Lab Cases",
            &[("Appt Date Time", 120.0), ("Appt Status", 75.0), ("Procedures", 200.0), ("Patient", 120.0), ("Status", 100.0), ("Lab", 75.0), ("Lab Phone", 100.0), ("Instructions", 100.0)],
        );
        for r in rows {
            g.add(cells(r.cells.clone())).key = r.lab_case_num;
        }
        g
    }

    // ---- User Password ----

    /// File > User Password: refused for a central (CEMT) user.
    pub fn user_password_open_check(&self) -> Result<()> {
        if self.user.user_num_cemt != 0 {
            return fail("Use the CEMT tool to change your password.");
        }
        Ok(())
    }

    /// FormUserPassword's Save, then Userods.UpdatePassword for the current user: the current password checked, the
    /// strong-password rule (PasswordsMustBeStrong), the password stored in 24.3's SHA3-512 form, PasswordIsStrong
    /// kept either way, Userods.Validate, then the Security signal.
    pub fn user_password_change(&mut self, current: &str, new_password: &str) -> Result<()> {
        if !crate::auth::password_matches(&self.user.password, current) {
            return fail("Current password incorrect.");
        }
        let special = self.db.pref("PasswordsStrongIncludeSpecial")?.as_deref() == Some("1");
        let why = crate::setup_security::password_strength(new_password, special);
        if self.db.pref("PasswordsMustBeStrong")?.as_deref() == Some("1") && !why.is_empty() {
            return fail(why);
        }
        let old = self.db.select_one::<Userod>(self.user.user_num)?.unwrap_or_else(|| self.user.clone());
        let mut n = old.clone();
        n.password = crate::setup_security::hash_password(new_password);
        n.password_is_strong = why.is_empty();
        // GetGroups (not CEMT groups).
        let groups: Vec<i64> = self
            .db
            .rows("SELECT usergroup.UserGroupNum FROM usergroupattach INNER JOIN usergroup ON usergroup.UserGroupNum=usergroupattach.UserGroupNum WHERE usergroupattach.UserNum=? AND usergroup.UserGroupNumCEMT=0", (n.user_num,))?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        if groups.is_empty() {
            return fail("The current user must be in at least one user group.");
        }
        // Userods.Validate(false, user, excludeHiddenUsers: true, groups).
        if !n.is_hidden {
            let unique = |s: &mut Session, cemt: bool| -> Result<bool> {
                if n.user_name.is_empty() {
                    return Ok(false);
                }
                let sql = format!("SELECT COUNT(*) FROM userod WHERE UserName=? AND UserNum !=? AND IsHidden=0 {}", if cemt { "AND UserNumCEMT!=0" } else { "" });
                Ok(s.db.rows(&sql, (n.user_name.clone(), n.user_num))?[0][0].as_i64() == 0)
            };
            if !unique(self, true)? {
                return fail("UserName already in use by CEMT member.");
            }
            if !unique(self, false)? {
                return fail("UserName already in use.");
            }
        }
        let list = groups.iter().map(|g| g.to_string()).collect::<Vec<_>>().join(",");
        let admin = self.db.rows(&format!("SELECT COUNT(*) FROM grouppermission WHERE PermType='{}' AND UserGroupNum IN ({list}) ", EnumPermType::SecurityAdmin.0), ())?[0][0].as_i64();
        if admin == 0 {
            let others = self.db.rows(
                "SELECT COUNT(*) FROM userod INNER JOIN usergroupattach ON usergroupattach.UserNum=userod.UserNum INNER JOIN grouppermission ON usergroupattach.UserGroupNum=grouppermission.UserGroupNum WHERE grouppermission.PermType=? AND userod.IsHidden =0 AND userod.UserNum != ?",
                (EnumPermType::SecurityAdmin.0, n.user_num),
            )?[0][0]
                .as_i64();
            if others == 0 {
                return fail("At least one user must have Security Admin permission.");
            }
        }
        if n.is_hidden && n.user_num_cemt == 0 && admin != 0 {
            return fail("Admins cannot be hidden.");
        }
        self.db.update(&n, &old)?;
        self.user.password = n.password.clone();
        self.user.password_is_strong = n.password_is_strong;
        signal(self, InvalidType::Security)
    }

    // ---- User Settings ----

    /// FrmUserSetting_Load.
    pub fn user_settings_open(&mut self) -> Result<UserSettings> {
        let u = self.user.user_num;
        let first = |s: &mut Session, t: UserOdFkeyType| -> Result<Option<UserOdPref>> {
            Ok(s.db.select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ? ORDER BY UserOdPrefNum", (u, t.0))?.into_iter().next())
        };
        let log_off = first(self, UserOdFkeyType::LogOffTimerOverride)?;
        let suppress = first(self, UserOdFkeyType::SuppressLogOffMessage)?;
        let chart = first(self, UserOdFkeyType::ToothChartUsesDiffColorByProv)?;
        Ok(UserSettings {
            log_off_minutes: log_off.map(|p| p.value_string).unwrap_or_default(),
            suppress_message: suppress.is_some(),
            diff_chart_color: chart.is_some(),
            suppress_pref: suppress.map(|p| p.user_od_pref_num),
            chart_pref: chart.map(|p| p.user_od_pref_num),
        })
    }

    /// FrmUserSetting's Save (SavePreferences): each box's preference row inserted or deleted, then the UserOdPrefs
    /// signal when anything changed.
    pub fn user_settings_save(&mut self, w: &UserSettings) -> Result<()> {
        let mut changed = false;
        for (on, pref, t) in [(w.suppress_message, w.suppress_pref, UserOdFkeyType::SuppressLogOffMessage), (w.diff_chart_color, w.chart_pref, UserOdFkeyType::ToothChartUsesDiffColorByProv)] {
            if on && pref.is_none() {
                let mut p = UserOdPref { user_num: self.user.user_num, fkey_type: t, ..Default::default() };
                self.db.insert(&mut p)?;
                changed = true;
            } else if !on {
                if let Some(num) = pref {
                    self.db.execute("DELETE FROM userodpref WHERE UserOdPrefNum = ?", (num,))?;
                    changed = true;
                }
            }
        }
        if changed {
            // Signalods.SetInvalid: this signal carries the user.
            let mut sig = Signalod { i_type: InvalidType::UserOdPrefs, f_key: self.user.user_num, f_key_type: "UserOd".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }
}

/// FormLabCases' Print (landscape): "Lab Cases", then the grid ("Lab case list printed").
pub fn lab_cases_doc(rows: &[LabCaseRow]) -> crate::sheets_print::Doc {
    let g = Session::lab_cases_grid(rows);
    crate::grid_print::GridPrint {
        headings: vec![("Lab Cases".into(), 13.0, true)],
        gap: 0,
        columns: g.columns.iter().map(|c| (c.heading.clone(), c.width as i32, crate::grid_print::ColAlign::Left)).collect(),
        rows: rows.iter().map(|r| r.cells.clone()).collect(),
        landscape: true,
        ..Default::default()
    }
    .doc()
}
