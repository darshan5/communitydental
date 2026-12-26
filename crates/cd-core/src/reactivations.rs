//! The Recall list's Reactivations tab (FormRecallList with ShowFeatureReactivations on): the list
//! (Reactivations.GetReactivationList with its filters, sort and the grid's cells), Edit Reactivation
//! (FormReactivationEdit), Set Status and the reactivation commlog the list makes (CommCreate with REACT).
//! E-mailing and texting reactivations need live services and are not built.
use crate::format::{name_lf, parse_short_date, short_date_raw};
use crate::recall_list::{long_desc, CommlogDraft};
use crate::{fail, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, Months, NaiveDate};

/// ReactivationListSort.
pub const REACT_SORTS: [&str; 4] = ["LastContacted", "BillingType", "Alphabetical", "LastSeen"];

/// The tab's boxes.
#[derive(Clone, Debug, Default)]
pub struct ReactFilter {
    /// datePickerReact: From (the earliest last visit) and To (the latest); blank is no limit.
    pub date_from: String,
    pub date_to: String,
    pub group_families: bool,
    pub show_do_not_contact: bool,
    pub exclude_inactive: bool,
    /// 0: all providers.
    pub prov_num: i64,
    /// 0: all sites.
    pub site_num: i64,
    /// 0: all billing types.
    pub billing_type: i64,
    /// ReactivationListSort.
    pub sort: usize,
    /// RecallListShowNumberReminders: 0 All, 1 Zero ... 7 SixPlus.
    pub show: usize,
    /// comboClinicReact (clinics on): Some(clinic); None is All (-1).
    pub clinic: Option<i64>,
}

/// A row: the PatRowTag and the cells.
#[derive(Clone, Debug, Default)]
pub struct ReactRow {
    pub pat_num: i64,
    /// ReactivationNum (0: never contacted for reactivation).
    pub reactivation_num: i64,
    pub status: i64,
    pub num_reminders: i32,
    pub guarantor: i64,
    pub contact_method: i64,
    pub do_not_contact: bool,
    pub cells: Vec<String>,
}

/// The tab.
#[derive(Clone, Debug, Default)]
pub struct ReactView {
    pub filter: ReactFilter,
    pub rows: Vec<ReactRow>,
    pub headings: Vec<(String, f32)>,
    pub providers: Vec<(i64, String)>,
    pub sites: Vec<(i64, String)>,
    pub show_sites: bool,
    pub billing_types: Vec<(i64, String)>,
    pub statuses: Vec<Def>,
    /// comboSetStatusReact: 0 None, else the status's index + 1.
    pub set_status: usize,
    /// comboShowReactivate's items after All (as the ReactivationCountContactMax allows).
    pub show_items: Vec<(usize, String)>,
    pub clinics: Option<Vec<(i64, String)>>,
}

/// Edit Reactivation.
#[derive(Clone, Debug, Default)]
pub struct ReactEdit {
    pub reactivation: Reactivation,
    pub is_new: bool,
    pub pat_name: String,
    pub date_last_contacted: String,
    pub statuses: Vec<Def>,
    /// 0 None, else the status's index + 1.
    pub status: usize,
    pub do_not_contact: bool,
    pub note: String,
}

/// What Edit Reactivation's Save or Delete did (its DialogResult).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactSaved {
    /// OK: saved, the status the same.
    Saved,
    /// Yes: saved with a new status; the list makes the reactivation commlog.
    StatusChanged,
    /// Abort: deleted.
    Deleted,
}

/// A date read through the text protocol (PIn.Date).
fn text_date(v: &Val) -> NaiveDate {
    let t = v.as_str();
    NaiveDate::parse_from_str(t.get(..10).unwrap_or(""), "%Y-%m-%d").unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap())
}

/// POut.Date.
fn out_date(d: NaiveDate) -> String {
    format!("'{}'", d.format("%Y-%m-%d"))
}

/// DateTime.ToString() for en-US (the last contacted box).
fn date_time_text(t: chrono::NaiveDateTime) -> String {
    use chrono::Timelike;
    let (pm, h) = t.hour12();
    format!("{} {}:{:02}:{:02} {}", t.format("%-m/%-d/%Y"), h, t.minute(), t.second(), if pm { "PM" } else { "AM" })
}

/// Recalls.GetContactFromMethod.
pub(crate) fn contact_from_method(method: i64, group: bool, hm: &str, wk: &str, cell: &str, guar_email: &str, email: &str, use_email: bool) -> String {
    match method {
        2 => format!("Hm:{hm}"),
        3 => format!("Wk:{wk}"),
        4 => format!("Cell:{cell}"),
        8 => format!("Text:{cell}"),
        5 => if group { guar_email.to_string() } else { email.to_string() },
        7 => "Mail".into(),
        1 => "DoNotCall".into(),
        6 => "SeeNotes".into(),
        _ => {
            if use_email && group && !guar_email.is_empty() {
                guar_email.to_string()
            } else if use_email && !group && !email.is_empty() {
                email.to_string()
            } else {
                format!("Hm:{hm}")
            }
        }
    }
}

impl Session {
    fn react_pref_i64(&mut self, name: &str) -> Result<i64> {
        Ok(self.db.pref(name)?.and_then(|s| s.trim().parse().ok()).unwrap_or(0))
    }

    fn react_pref_on(&mut self, name: &str) -> Result<bool> {
        Ok(self.db.pref(name)?.as_deref() == Some("1"))
    }

    /// The REACT commlog types (Defs.GetDefsForCategory(CommLogTypes, isShort) with ItemValue REACT).
    fn react_comm_types(&mut self, short: bool) -> Result<Vec<i64>> {
        let hidden = if short { " AND IsHidden = 0" } else { "" };
        Ok(self.db.select::<Def>(&format!("WHERE Category = ?{hidden} AND ItemValue = 'REACT' ORDER BY ItemOrder"), (DefCat::CommLogTypes.0,))?.into_iter().map(|d| d.def_num).collect())
    }

    /// Commlogs.GetTypeAuto(REACT): the REACT type, else the first commlog type (hidden ones included).
    fn react_type_auto(&mut self) -> Result<i64> {
        let defs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::CommLogTypes.0,))?;
        Ok(defs.iter().find(|d| d.item_value == "REACT").or(defs.first()).map_or(0, |d| d.def_num))
    }

    /// FormRecallList_Load's reactivation boxes (the dates from ReactivationDaysPast, the show list by
    /// ReactivationCountContactMax), without filling the grid (24.3 fills it when the tab is chosen).
    pub fn react_open(&mut self) -> Result<ReactView> {
        let today = self.today();
        let days = self.react_pref_i64("ReactivationDaysPast")?;
        let mut f = ReactFilter { group_families: self.react_pref_on("ReactivationGroupByFamily")?, exclude_inactive: false, ..Default::default() };
        if days != -1 {
            let to = today - chrono::Duration::days(days);
            // AddMonths(-36), as _reactDateStopOffset.
            f.date_from = short_date_raw(to.checked_sub_months(Months::new(36)).unwrap_or(to));
            f.date_to = short_date_raw(to);
        }
        let max = self.react_pref_i64("ReactivationCountContactMax")?;
        let mut show_items = vec![];
        for i in 0..=6i64 {
            if max > -1 && max < i + 1 {
                continue;
            }
            show_items.push(((i + 1) as usize, if i == 6 { "6+".to_string() } else { i.to_string() }));
        }
        let show_sites = !self.react_pref_on("EasyHidePublicHealth")?;
        let mut v = ReactView {
            filter: f,
            providers: self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().map(|p| (p.prov_num, long_desc(&p))).collect(),
            sites: if show_sites { self.db.select::<Site>("ORDER BY Description", ())?.into_iter().map(|s| (s.site_num, s.description)).collect() } else { vec![] },
            show_sites,
            billing_types: self
                .db
                .select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::BillingTypes.0,))?
                .into_iter()
                .map(|d| (d.def_num, d.item_name))
                .collect(),
            statuses: self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::RecallUnschedStatus.0,))?,
            show_items,
            ..Default::default()
        };
        if crate::clinics_more::on(&mut self.db)? {
            let user = self.user.clone();
            let mut list = vec![(0, "Unassigned".to_string())];
            for c in crate::clinics::for_user(&mut self.db, &user, false)? {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            v.clinics = Some(list);
            v.filter.clinic = Some(crate::clinics::current());
        }
        Ok(v)
    }

    /// FillReactivationGrid: the REACT type check, Reactivations.GetReactivationList and the grid's cells.
    pub fn react_fill(&mut self, v: &mut ReactView) -> Result<()> {
        if self.react_comm_types(false)?.is_empty() {
            return fail("First you must set up a Reactivation commlog type in definitions");
        }
        let f = v.filter.clone();
        let ok = |t: &str| t.trim().is_empty() || parse_short_date(t).is_some();
        if !ok(&f.date_from) || !ok(&f.date_to) {
            return fail("Please fix data entry errors first.");
        }
        let date_since = parse_short_date(&f.date_to).unwrap_or(NaiveDate::from_ymd_opt(9999, 12, 31).unwrap());
        let date_stop = parse_short_date(&f.date_from).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        let clinics_on = v.clinics.is_some();
        let clinic = if clinics_on { f.clinic.unwrap_or(-1) } else { -1 };
        let site = if !v.show_sites { 0 } else { f.site_num };
        let types = self.react_comm_types(true)?;
        v.rows.clear();
        v.headings = headings(clinics_on, v.show_sites);
        if types.is_empty() {
            return Ok(());
        }
        let interval = self.react_pref_i64("ReactivationContactInterval")?;
        let mut statuses = vec!["0", "4"];
        if !f.exclude_inactive {
            statuses.push("2");
        }
        let g = f.group_families;
        let mut cmd = format!(
            "SELECT pat.PatNum,pat.LName,pat.FName,pat.MiddleI,pat.Preferred,pat.Guarantor,pat.PatStatus,pat.Birthdate,pat.PriProv,\
             COALESCE(billingtype.ItemName,'') AS BillingType,pat.ClinicNum,pat.SiteNum,pat.PreferRecallMethod,'' AS ContactMethod,\
             pat.HmPhone,pat.WirelessPhone,pat.WkPhone,{email}MAX(proc.ProcDate) AS DateLastProc,\
             COALESCE(comm.DateLastContacted,'') AS DateLastContacted,COALESCE(comm.ContactedCount,0) AS ContactedCount,\
             COALESCE(react.ReactivationNum,0) AS ReactivationNum,COALESCE(react.ReactivationStatus,0) AS ReactivationStatus,\
             COALESCE(react.DoNotContact,0) as DoNotContact,react.ReactivationNote,guarantor.PatNum as GuarNum,\
             guarantor.LName as GuarLName,guarantor.FName as GuarFName \
             FROM patient pat \
             INNER JOIN procedurelog proc ON pat.PatNum=proc.PatNum AND proc.ProcStatus=2 \
             INNER JOIN procedurecode ON procedurecode.CodeNum=proc.CodeNum AND procedurecode.ProcCode NOT IN ('D9986','D9987') \
             LEFT JOIN appointment appt ON pat.PatNum=appt.PatNum AND appt.AptDateTime >= CURDATE() \
             LEFT JOIN (SELECT commlog.PatNum,MAX(commlog.CommDateTime) AS DateLastContacted,COUNT(*) AS ContactedCount FROM commlog \
             WHERE commlog.CommType IN ({types}) GROUP BY commlog.PatNum) comm ON pat.PatNum=comm.PatNum \
             LEFT JOIN reactivation react ON pat.PatNum=react.PatNum \
             LEFT JOIN definition billingtype ON pat.BillingType=billingtype.DefNum \
             INNER JOIN patient guarantor ON pat.Guarantor=guarantor.PatNum \
             WHERE pat.PatStatus IN ({st}) ",
            email = if g { "COALESCE(guarantor.Email,pat.Email,'') AS Email," } else { "pat.Email," },
            types = types.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(","),
            st = statuses.join(","),
        );
        if f.prov_num > 0 {
            cmd += &format!(" AND pat.PriProv={}", f.prov_num);
        }
        if clinic > -1 {
            cmd += &format!(" AND pat.ClinicNum={clinic}");
        }
        if site > 0 {
            cmd += &format!(" AND pat.SiteNum={site}");
        }
        if f.billing_type > 0 {
            cmd += &format!(" AND pat.BillingType={}", f.billing_type);
        }
        if !f.show_do_not_contact {
            cmd += " AND (react.DoNotContact IS NULL OR react.DoNotContact=0)";
        }
        if interval > -1 {
            let d = self.today() - chrono::Duration::days(interval);
            cmd += &format!(" AND (comm.DateLastContacted IS NULL OR comm.DateLastContacted <= '{} 00:00:00') ", d.format("%Y-%m-%d"));
        }
        let max = self.react_pref_i64("ReactivationCountContactMax")?;
        match f.show {
            7 => cmd += " AND ContactedCount>=6 ",
            1 => cmd += " AND (comm.ContactedCount=0 OR comm.ContactedCount IS NULL) ",
            0 => cmd += &format!(" AND (comm.ContactedCount < {max} OR comm.ContactedCount IS NULL) "),
            n => {
                let filter = n as i64 - 1;
                cmd += &format!(" AND comm.ContactedCount={} ", if max > 0 && max < filter { max } else { filter });
            }
        }
        cmd += &format!(" GROUP BY pat.PatNum HAVING MAX(proc.ProcDate) < {} AND MAX(proc.ProcDate) >= {} AND MIN(appt.AptDateTime) IS NULL ", out_date(date_since), out_date(date_stop));
        cmd += match f.sort {
            0 => if g { " ORDER BY IF(comm.DateLastContacted='' OR comm.DateLastContacted IS NULL,1,0),comm.DateLastContacted,guarantor.LName,guarantor.FName" } else { " ORDER BY IF(comm.DateLastContacted='' OR comm.DateLastContacted IS NULL,1,0),comm.DateLastContacted" },
            1 => if g { " ORDER BY billingtype.ItemName,DateLastContacted,guarantor.LName,guarantor.FName" } else { " ORDER BY billingtype.ItemName,DateLastContacted" },
            2 => if g { " ORDER BY guarantor.LName,guarantor.FName,pat.FName" } else { " ORDER BY pat.LName,pat.FName" },
            _ => " ORDER BY MAX(proc.ProcDate)",
        };
        let raw = self.db.rows_text(&cmd)?;
        let use_email = self.react_pref_on("RecallUseEmailIfHasEmailAddress")?;
        let provs = self.db.select::<Provider>("", ())?;
        let clinics = if clinics_on { self.db.select::<Clinic>("", ())? } else { vec![] };
        let sites = if v.show_sites { self.db.select::<Site>("", ())? } else { vec![] };
        let defs = self.db.select::<Def>("WHERE Category = ?", (DefCat::RecallUnschedStatus.0,))?;
        let today = self.today();
        let s = |x: &Val| x.as_str();
        for r in &raw {
            // 0 PatNum,1 LName,2 FName,3 MiddleI,4 Preferred,5 Guarantor,6 PatStatus,7 Birthdate,8 PriProv,9 BillingType,10 ClinicNum,
            // 11 SiteNum,12 PreferRecallMethod,13 ContactMethod,14 HmPhone,15 WirelessPhone,16 WkPhone,17 Email,18 DateLastProc,
            // 19 DateLastContacted,20 ContactedCount,21 ReactivationNum,22 ReactivationStatus,23 DoNotContact,24 ReactivationNote
            let last = text_date(&r[18]);
            let method = r[12].as_i64();
            let email = s(&r[17]);
            let contact = contact_from_method(method, g, &s(&r[14]), &s(&r[16]), &s(&r[15]), &email, &email, use_email);
            let status = r[22].as_i64();
            let mut cells = vec![
                if last.year() > 1 { short_date_raw(last) } else { "1/1/0001".into() },
                name_lf(&s(&r[1]), &s(&r[2]), &s(&r[4]), &s(&r[3])),
                crate::report_lists::date_to_age(text_date(&r[7]), today).to_string(),
                provs.iter().find(|p| p.prov_num == r[8].as_i64()).map(long_desc).unwrap_or_default(),
            ];
            if clinics_on {
                cells.push(clinics.iter().find(|c| c.clinic_num == r[10].as_i64()).map(|c| c.description.clone()).unwrap_or_default());
            }
            if v.show_sites {
                cells.push(sites.iter().find(|x| x.site_num == r[11].as_i64()).map(|x| x.description.clone()).unwrap_or_default());
            }
            cells.push(s(&r[9]));
            cells.push(s(&r[20]));
            cells.push(s(&r[19]));
            cells.push(contact);
            cells.push(if status > 0 { defs.iter().find(|d| d.def_num == status).map(|d| d.item_name.clone()).unwrap_or_default() } else { String::new() });
            cells.push(s(&r[24]));
            v.rows.push(ReactRow {
                pat_num: r[0].as_i64(),
                reactivation_num: r[21].as_i64(),
                status,
                num_reminders: r[20].as_i64() as i32,
                guarantor: r[5].as_i64(),
                contact_method: method,
                do_not_contact: r[23].as_i64() != 0,
                cells,
            });
        }
        Ok(())
    }

    /// FormReactivationEdit's load, for a patient never contacted (0) or a reactivation.
    pub fn react_edit_open(&mut self, pat_num: i64, reactivation_num: i64) -> Result<ReactEdit> {
        let (reactivation, is_new) = if reactivation_num == 0 {
            (Reactivation { pat_num, ..Default::default() }, true)
        } else {
            match self.db.select_one::<Reactivation>(reactivation_num)? {
                Some(r) => (r, false),
                None => return fail("Reactivation for this patient has been removed."),
            }
        };
        let pat = self.db.select_one::<Patient>(reactivation.pat_num)?.unwrap_or_default();
        let types: Vec<i64> = {
            let defs = self.db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::CommLogTypes.0,))?;
            match defs.iter().find(|d| d.item_value == "REACT").or(defs.first()) {
                Some(d) => vec![d.def_num],
                None => vec![],
            }
        };
        let mut last = String::new();
        if let Some(t) = types.first() {
            let r = self.db.rows_text(&format!("SELECT MAX(commlog.CommDateTime) AS DateLastContacted FROM commlog WHERE commlog.CommType={t} AND commlog.PatNum={} GROUP BY commlog.PatNum", reactivation.pat_num))?;
            if let Some(x) = r.first() {
                let d = chrono::NaiveDateTime::parse_from_str(&x[0].as_str(), "%Y-%m-%d %H:%M:%S").unwrap_or(cd_model::table::MIN_DATETIME);
                if d.year() > 1 {
                    last = date_time_text(d);
                }
            }
        }
        let statuses = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::RecallUnschedStatus.0,))?;
        let status = statuses.iter().position(|d| d.def_num == reactivation.reactivation_status).map_or(0, |i| i + 1);
        Ok(ReactEdit {
            pat_name: crate::format::name_fl(&pat.l_name, &pat.f_name, &pat.preferred, &pat.middle_i),
            date_last_contacted: last,
            status,
            do_not_contact: reactivation.do_not_contact,
            note: reactivation.reactivation_note.clone(),
            statuses,
            reactivation,
            is_new,
        })
    }

    /// Save: inserted or updated; StatusChanged when the status differs.
    pub fn react_edit_save(&mut self, e: &mut ReactEdit) -> Result<ReactSaved> {
        let new_status = if e.status == 0 { 0 } else { e.statuses[e.status - 1].def_num };
        let changed = e.reactivation.reactivation_status != new_status;
        e.reactivation.reactivation_status = new_status;
        e.reactivation.reactivation_note = e.note.clone();
        e.reactivation.do_not_contact = e.do_not_contact;
        if e.is_new {
            self.db.insert(&mut e.reactivation)?;
            e.is_new = false;
        } else {
            let old = self.db.select_one::<Reactivation>(e.reactivation.reactivation_num)?.unwrap_or_default();
            self.db.update(&e.reactivation, &old)?;
        }
        Ok(if changed { ReactSaved::StatusChanged } else { ReactSaved::Saved })
    }

    /// Delete (after "Delete this Reactivation?").
    pub fn react_edit_delete(&mut self, e: &ReactEdit) -> Result<ReactSaved> {
        if !e.is_new {
            self.db.execute("DELETE FROM reactivation WHERE ReactivationNum = ?", (e.reactivation.reactivation_num,))?;
        }
        Ok(ReactSaved::Deleted)
    }

    /// CommCreate(REACT): the commlog to show for the patients chosen ("Reactivation  reminder.  status" when asked;
    /// `status` is the status the edit window chose, else the Set Status box's).
    pub fn react_commlog(&mut self, v: &ReactView, pat_nums: &[i64], include_note: bool, status: i64) -> Result<CommlogDraft> {
        if pat_nums.is_empty() {
            return fail(if v.rows.is_empty() { "There are no Patients in the table.  Must have at least one." } else { "Please select a patient first." });
        }
        let mut c = Commlog {
            pat_num: pat_nums[0],
            comm_date_time: crate::tasks_edit::client_now(),
            sent_or_received: CommSentOrReceived::Sent,
            mode: CommItemMode::Phone,
            comm_type: self.react_type_auto()?,
            user_num: self.user.user_num,
            ..Default::default()
        };
        if include_note {
            let name = if status > 0 {
                self.db.select_one::<Def>(status)?.map(|d| d.item_name).unwrap_or_default()
            } else if v.set_status > 0 {
                v.statuses[v.set_status - 1].item_name.clone()
            } else {
                "Status None".to_string()
            };
            c.note = format!("Reactivation  reminder.  {name}");
        }
        Ok(CommlogDraft { commlog: c, pat_nums: pat_nums.to_vec() })
    }

    /// Set Status: a reactivation made for patients without one, the status set on the others, then the commlog to show.
    pub fn react_set_status(&mut self, v: &ReactView, rows: &[usize]) -> Result<CommlogDraft> {
        if rows.is_empty() {
            return self.react_commlog(v, &[], true, 0);
        }
        let status = if v.set_status > 0 { v.statuses[v.set_status - 1].def_num } else { 0 };
        let mut pats = vec![];
        for i in rows {
            let Some(r) = v.rows.get(*i) else { continue };
            if r.reactivation_num == 0 {
                let mut x = Reactivation { pat_num: r.pat_num, reactivation_status: status, ..Default::default() };
                self.db.insert(&mut x)?;
            } else {
                self.db.execute(&format!("UPDATE reactivation SET ReactivationStatus={status} WHERE ReactivationNum={}", r.reactivation_num), ())?;
            }
            pats.push(r.pat_num);
        }
        self.react_commlog(v, &pats, true, 0)
    }

    /// After the commlog window (saved or not): the copies for the other patients chosen when saved.
    pub fn react_commlog_copies(&mut self, d: &CommlogDraft) -> Result<()> {
        for p in d.pat_nums.iter().skip(1) {
            let mut o = d.commlog.clone();
            o.commlog_num = 0;
            o.pat_num = *p;
            self.db.insert(&mut o)?;
        }
        Ok(())
    }
}

/// The grid's columns.
pub fn headings(clinics: bool, sites: bool) -> Vec<(String, f32)> {
    let mut h = vec![("Last Seen", 75.0), ("Patient", 90.0), ("Age", 30.0), ("Provider", 90.0)];
    if clinics {
        h.push(("Clinic", 75.0));
    }
    if sites {
        h.push(("Site", 75.0));
    }
    h.extend([("Billing Type", 85.0), ("#Remind", 55.0), ("Last Contacted", 100.0), ("Contact", 100.0), ("Status", 80.0), ("Note", 150.0)]);
    h.into_iter().map(|(a, b)| (a.to_string(), b)).collect()
}

impl ReactView {
    /// SetFamilyColors, as the recall grid.
    pub fn family_red(&self, selected: &[usize]) -> Vec<bool> {
        let mut out = vec![false; self.rows.len()];
        if selected.len() != 1 {
            return out;
        }
        let Some(g) = self.rows.get(selected[0]).map(|r| r.guarantor) else { return out };
        let mut n = 0;
        for (i, r) in self.rows.iter().enumerate() {
            if r.guarantor == g {
                out[i] = true;
                n += 1;
            }
        }
        if n == 1 {
            out[selected[0]] = false;
        }
        out
    }
}
