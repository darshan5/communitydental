//! Lists > Recall (FormRecallList): the recall list (Recalls.GetRecallList with its filters, reminder counting and
//! sort, the display fields, conflicting recall types), Set Status and the commlog it makes, the commlog after a
//! recall is edited from the list, the Commlog button, the Recently Contacted tab (Recalls.GetRecentRecalls) and the
//! undo tool (FormRecallListUndo). Scheduling (recall_sched.rs) and postcards and labels (recall_print.rs) are built; the recall report, single labels, e-mailing, texting and Web Sched are not.
use crate::format::{name_lf, parse_short_date, short_date_raw};
use crate::recall_edit::interval_text;
use crate::{fail, security_log, Result, Session};
use cd_model::table::Val;
use cd_model::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use std::cmp::Ordering;
use std::collections::HashMap;

/// RecallListSort.
pub const SORTS: [&str; 3] = ["DueDate", "Alphabetical", "BillingType"];
/// RecallListShowNumberReminders after All: 0..5 and 6+.
pub const SHOW_REMINDERS: [&str; 7] = ["0", "1", "2", "3", "4", "5", "6+"];

/// The default display fields of the recall list (DisplayFields.GetDefaultList(RecallList)).
const DEFAULT_FIELDS: [(&str, i32); 10] =
    [("Due Date", 75), ("Patient", 120), ("Age", 30), ("Type", 60), ("Interval", 50), ("#Remind", 55), ("LastRemind", 75), ("Contact", 120), ("Status", 130), ("Note", 215)];

/// The recall tab's boxes.
#[derive(Clone, Debug, Default)]
pub struct RecallFilter {
    pub date_from: String,
    pub date_to: String,
    pub group_families: bool,
    /// 0: all providers.
    pub prov_num: i64,
    /// 0: all sites.
    pub site_num: i64,
    pub sort: usize,
    /// 0 All, then 1 = zero reminders ... 7 = six or more (RecallListShowNumberReminders).
    pub show_reminders: usize,
    pub include_reminded: bool,
    pub show_conflicting: bool,
    /// The recall types chosen (empty: all those offered).
    pub recall_types: Vec<i64>,
    /// comboClinicRecalls (clinics on): Some(clinic) filters patient.ClinicNum (0 is Unassigned); None is All (and
    /// without clinics, -1 in 24.3).
    pub clinic: Option<i64>,
}

/// A row of the recall grid (the PatRowTag and the cells of the display fields).
#[derive(Clone, Debug, Default)]
pub struct RecallListRow {
    pub pat_num: i64,
    pub recall_num: i64,
    pub status: i64,
    pub guarantor: i64,
    pub num_reminders: i32,
    pub date_due: NaiveDate,
    /// The patient's PreferRecallMethod (ContactMethod), for picking whom to mail.
    pub contact_method: i64,
    pub cells: Vec<String>,
}

/// A row of the Recently Contacted grid.
#[derive(Clone, Debug, Default)]
pub struct RecentRow {
    pub pat_num: i64,
    pub cells: Vec<String>,
}

/// The window.
#[derive(Clone, Debug, Default)]
pub struct RecallListView {
    pub filter: RecallFilter,
    /// (InternalName, heading, width).
    pub fields: Vec<(String, String, i32)>,
    pub rows: Vec<RecallListRow>,
    pub providers: Vec<(i64, String)>,
    pub sites: Vec<(i64, String)>,
    pub show_sites: bool,
    pub statuses: Vec<Def>,
    /// 0 None, else the status's index + 1.
    pub set_status: usize,
    pub recall_types: Vec<RecallType>,
    pub show_reactivations: bool,
    pub remind_from: String,
    pub remind_to: String,
    pub recent: Vec<RecentRow>,
    /// comboClinicRecalls's items (clinics on): Unassigned (0) and the user's clinics; All is offered unless
    /// EnterpriseApptList is on. None without clinics.
    pub clinics: Option<Vec<(i64, String)>>,
    pub clinic_all_allowed: bool,
}

/// A commlog to show in the commlog window, then saved for every patient chosen.
#[derive(Clone, Debug, Default)]
pub struct CommlogDraft {
    pub commlog: Commlog,
    pub pat_nums: Vec<i64>,
}

fn dv(v: &Val) -> NaiveDate {
    v.as_date()
}

/// C#'s culture string comparison, near enough for names.
fn cmp_str(a: &str, b: &str) -> Ordering {
    crate::format::compare_codes(a, b)
}

impl Session {
    fn rl_pref_i64(&mut self, name: &str) -> Result<i64> {
        Ok(self.db.pref(name)?.and_then(|s| s.trim().parse().ok()).unwrap_or(0))
    }

    fn rl_pref_on(&mut self, name: &str) -> Result<bool> {
        Ok(self.db.pref(name)?.as_deref() == Some("1"))
    }

    /// Commlogs.GetTypeAuto.
    pub(crate) fn comm_type_auto(&mut self, value: &str) -> Result<i64> {
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::CommLogTypes.0,))?;
        Ok(defs.iter().find(|d| d.item_value == value).or(defs.first()).map_or(0, |d| d.def_num))
    }

    /// FormRecallList_Load: the boxes as 24.3 fills them, then the list.
    pub fn recall_list_open(&mut self) -> Result<RecallListView> {
        let today = self.today();
        let past = self.rl_pref_i64("RecallDaysPast")?;
        let future = self.rl_pref_i64("RecallDaysFuture")?;
        let mut f = RecallFilter { group_families: self.rl_pref_on("RecallGroupByFamily")?, ..Default::default() };
        f.date_from = if past == -1 { String::new() } else { short_date_raw(today - chrono::Duration::days(past)) };
        f.date_to = if future == -1 { String::new() } else { short_date_raw(today + chrono::Duration::days(future)) };
        let showing = self.db.pref("RecallTypesShowingInList")?.unwrap_or_default();
        let all_types = self.db.select::<RecallType>("ORDER BY Description", ())?;
        let recall_types: Vec<RecallType> =
            if showing.is_empty() { all_types } else { all_types.into_iter().filter(|t| showing.split(',').any(|s| s == t.recall_type_num.to_string())).collect() };
        let show_sites = !self.rl_pref_on("EasyHidePublicHealth")?;
        let providers = self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().map(|p| (p.prov_num, long_desc(&p))).collect();
        let sites = if show_sites { self.db.select::<Site>("ORDER BY Description", ())?.into_iter().map(|s| (s.site_num, s.description)).collect() } else { vec![] };
        let fields = self.db.select::<DisplayField>("WHERE Category = ? ORDER BY ItemOrder", (DisplayFieldCategory::RecallList.0,))?;
        let fields = if fields.is_empty() {
            DEFAULT_FIELDS.iter().map(|(n, w)| (n.to_string(), n.to_string(), *w)).collect()
        } else {
            fields.into_iter().map(|d| (d.internal_name.clone(), if d.description.is_empty() { d.internal_name } else { d.description }, d.column_width)).collect()
        };
        let mut v = RecallListView {
            filter: f,
            fields,
            providers,
            sites,
            show_sites,
            statuses: self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::RecallUnschedStatus.0,))?,
            recall_types,
            show_reactivations: self.rl_pref_on("ShowFeatureReactivations")?,
            remind_from: short_date_raw(today.checked_sub_months(chrono::Months::new(1)).unwrap_or(today)),
            remind_to: short_date_raw(today),
            ..Default::default()
        };
        if crate::clinics_more::on(&mut self.db)? {
            // ComboBoxClinicPicker with IncludeAll (not with EnterpriseApptList) and IncludeUnassigned: the current
            // clinic chosen.
            let user = self.user.clone();
            let mut list = vec![(0, "Unassigned".to_string())];
            for c in crate::clinics::for_user(&mut self.db, &user, false)? {
                list.push((c.clinic_num, c.abbr.clone()));
            }
            v.clinics = Some(list);
            v.clinic_all_allowed = !self.rl_pref_on("EnterpriseApptList")?;
            v.filter.clinic = Some(crate::clinics::current());
        }
        self.recall_list_fill(&mut v)?;
        Ok(v)
    }

    /// FillRecalls: the list read again (Recalls.GetRecallList), the conflicting types filter, the grid's cells.
    pub fn recall_list_fill(&mut self, v: &mut RecallListView) -> Result<()> {
        let f = &v.filter;
        let ok = |t: &str| t.trim().is_empty() || parse_short_date(t).is_some();
        if !ok(&f.date_from) || !ok(&f.date_to) {
            return fail("Please fix data entry errors first.");
        }
        let from = parse_short_date(&f.date_from).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        let to = parse_short_date(&f.date_to).unwrap_or(NaiveDate::from_ymd_opt(9999, 12, 31).unwrap());
        let types: Vec<i64> = if f.recall_types.is_empty() { vec![] } else { f.recall_types.clone() };
        let table = self.recall_list_table(from, to, f.group_families, f.prov_num, f.clinic, f.site_num, f.sort, f.show_reminders, f.include_reminded, &types)?;
        let conflicting = if f.show_conflicting { self.recall_conflicting(&table.iter().map(|r| r.pat_num).collect::<Vec<_>>())? } else { vec![] };
        let specials = [self.rl_pref_i64("RecallTypeSpecialProphy")?, self.rl_pref_i64("RecallTypeSpecialChildProphy")?, self.rl_pref_i64("RecallTypeSpecialPerio")?];
        v.rows.clear();
        for r in table {
            if v.filter.show_conflicting && (!conflicting.contains(&r.pat_num) || !specials.contains(&r.recall_type_num)) {
                continue;
            }
            let cells = v
                .fields
                .iter()
                .map(|(n, _, _)| match n.as_str() {
                    "Due Date" => r.due_text.clone(),
                    "Patient" => r.patient_name.clone(),
                    "Age" => r.age.to_string(),
                    "Type" => r.recall_type.clone(),
                    "Interval" => r.interval.clone(),
                    "#Remind" => r.reminders_text.clone(),
                    "LastRemind" => r.last_remind.clone(),
                    "Contact" => r.contact.clone(),
                    "Status" => r.status_text.clone(),
                    "Note" => r.note.clone(),
                    "BillingType" => r.billing_type.clone(),
                    "WebSched" => r.web_sched_desc.clone(),
                    "Carrier Name" => r.carrier_name.clone(),
                    _ => String::new(),
                })
                .collect();
            v.rows.push(RecallListRow {
                pat_num: r.pat_num,
                recall_num: r.recall_num,
                status: r.recall_status,
                guarantor: r.guarantor,
                num_reminders: r.num_reminders,
                date_due: r.date_due,
                contact_method: r.contact_method,
                cells,
            });
        }
        Ok(())
    }

    /// Recalls.GetRecallList (not ASAP, not for Web Sched).
    #[allow(clippy::too_many_arguments)]
    fn recall_list_table(&mut self, from: NaiveDate, to: NaiveDate, group: bool, prov: i64, clinic: Option<i64>, site: i64, sort: usize, show: usize, show_reminded: bool, types: &[i64]) -> Result<Vec<TableRow>> {
        self.recall_list_table_for(from, to, group, prov, clinic, site, sort, show, show_reminded, types, None)
    }

    /// Recalls.GetRecallList with isAsap (the ASAP list's recalls tab), sorted by due date: the rows as the recall
    /// list's display fields read them.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn recall_list_rows_asap(&mut self, from: NaiveDate, to: NaiveDate, group: bool, prov: i64, clinic: Option<i64>, site: i64, show: usize, codes: Option<(String, String)>) -> Result<Vec<AsapRecallRow>> {
        let rows = self.recall_list_table_for(from, to, group, prov, clinic, site, 0, show, true, &[], Some(codes.unwrap_or_default()))?;
        Ok(rows
            .into_iter()
            .map(|r| AsapRecallRow {
                recall_num: r.recall_num,
                pat_num: r.pat_num,
                due_text: r.due_text,
                patient_name: r.patient_name,
                age: r.age,
                recall_type: r.recall_type,
                interval: r.interval,
                reminders_text: r.reminders_text,
                last_remind: r.last_remind,
                contact: r.contact,
                status_text: r.status_text,
                note: r.note,
                billing_type: r.billing_type,
                web_sched_desc: r.web_sched_desc,
            })
            .collect())
    }

    #[allow(clippy::too_many_arguments)]
    fn recall_list_table_for(&mut self, from: NaiveDate, to: NaiveDate, group: bool, prov: i64, clinic: Option<i64>, site: i64, sort: usize, show: usize, show_reminded: bool, types: &[i64], asap: Option<(String, String)>) -> Result<Vec<TableRow>> {
        let mut sql = "SELECT recall.RecallNum,recall.PatNum,recall.DateDue,recall.DatePrevious,recall.RecallInterval,recall.RecallStatus,recall.Note,\
            recall.DisableUntilBalance,recall.DisableUntilDate,recalltype.Description recalltype,recall.Priority,recall.RecallTypeNum, \
            patient.PatNum,patient.LName,patient.FName,patient.Preferred,patient.Birthdate,patient.HmPhone,patient.WkPhone,\
            patient.WirelessPhone,patient.Email,patient.ClinicNum,patient.PreferRecallMethod,patient.BillingType,\
            patient.Guarantor,patguar.LName guarLName,patguar.FName guarFName,patguar.Email guarEmail,patguar.InsEst,patguar.BalTotal,\
            GROUP_CONCAT(carrier.CarrierName SEPARATOR ',\r\n') AS CarrierName \
            FROM recall \
            INNER JOIN patient ON recall.PatNum=patient.PatNum \
            INNER JOIN patient patguar ON patient.Guarantor=patguar.PatNum \
            INNER JOIN recalltype ON recall.RecallTypeNum=recalltype.RecallTypeNum \
            LEFT JOIN patplan ON patient.PatNum=patplan.PatNum \
            LEFT JOIN inssub ON patplan.InsSubNum=inssub.InsSubNum \
            LEFT JOIN insplan ON inssub.PlanNum=insplan.PlanNum \
            LEFT JOIN carrier ON insplan.CarrierNum=carrier.CarrierNum "
            .to_string();
        if let Some((start, end)) = &asap {
            if !start.is_empty() {
                let e = |x: &str| x.replace('\\', "\\\\").replace('\'', "\\'");
                sql += &format!(
                    "INNER JOIN (SELECT DISTINCT(RecallTypeNum) recallTypeNum FROM recalltrigger \
                    INNER JOIN procedurecode ON procedurecode.CodeNum=recalltrigger.CodeNum \
                    WHERE procedurecode.ProcCode BETWEEN '{}' AND '{}') coderange ON coderange.RecallTypeNum=recalltype.RecallTypeNum ",
                    e(start),
                    e(end)
                );
            }
            sql += &format!("WHERE recall.DateDue BETWEEN '{}' AND '{}' AND YEAR(recall.DateScheduled) < 1880 AND recall.Priority={} ", from.format("%Y-%m-%d"), to.format("%Y-%m-%d"), ApptPriority::ASAP.0);
        } else {
        sql += &format!("WHERE recall.DateDue BETWEEN '{}' AND '{}' AND recall.IsDisabled=0 ", from.format("%Y-%m-%d"), to.format("%Y-%m-%d"));
        let mut cur: Vec<String> = self.db.pref("RecallTypesShowingInList")?.unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
        if !types.is_empty() {
            let chosen: Vec<String> = types.iter().map(|t| t.to_string()).collect();
            cur = if cur.is_empty() { chosen } else { cur.into_iter().filter(|c| chosen.contains(c)).collect::<Vec<_>>() };
            // Intersect keeps distinct values in the first list's order.
            let mut seen = vec![];
            cur.retain(|c| if seen.contains(c) { false } else { seen.push(c.clone()); true });
        }
        if !cur.is_empty() {
            sql += &format!("AND recall.RecallTypeNum IN({}) ", cur.join(","));
        }
        if self.rl_pref_on("RecallExcludeIfAnyFutureAppt")? {
            sql += "AND NOT EXISTS(SELECT * FROM appointment WHERE appointment.PatNum=recall.PatNum AND appointment.AptDateTime>CURDATE() AND appointment.AptStatus=1) ";
        } else {
            sql += "AND recall.DateScheduled='0001-01-01' ";
        }
        }
        sql += "AND patient.PatStatus=0 ";
        if prov > 0 {
            sql += &format!("AND (patient.PriProv={prov} OR patient.SecProv={prov}) ");
        }
        if let Some(c) = clinic {
            sql += &format!("AND patient.ClinicNum={c} ");
        }
        if site > 0 {
            sql += &format!("AND patient.SiteNum={site} ");
        }
        sql += "GROUP BY recall.RecallNum";
        let raw = self.db.rows(&sql, ())?;
        if raw.is_empty() {
            return Ok(vec![]);
        }
        // Columns: 0 RecallNum,1 PatNum,2 DateDue,3 DatePrevious,4 RecallInterval,5 RecallStatus,6 Note,7 DisableUntilBalance,
        // 8 DisableUntilDate,9 recalltype,10 Priority,11 RecallTypeNum,12 PatNum,13 LName,14 FName,15 Preferred,16 Birthdate,
        // 17 HmPhone,18 WkPhone,19 WirelessPhone,20 Email,21 ClinicNum,22 PreferRecallMethod,23 BillingType,24 Guarantor,
        // 25 guarLName,26 guarFName,27 guarEmail,28 InsEst,29 BalTotal,30 CarrierName
        let mut order: Vec<i64> = vec![];
        let mut by_pat: HashMap<i64, Vec<&Vec<Val>>> = HashMap::new();
        for r in &raw {
            let p = r[1].as_i64();
            if !by_pat.contains_key(&p) {
                order.push(p);
            }
            by_pat.entry(p).or_default().push(r);
        }
        let mut guar_max: HashMap<i64, NaiveDate> = HashMap::new();
        for r in &raw {
            let g = r[24].as_i64();
            let d = dv(&r[2]);
            let e = guar_max.entry(g).or_insert(d);
            if d > *e {
                *e = d;
            }
        }
        let recall_type = self.comm_type_auto("RECALL")?;
        let pats = order.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
        // Commlog dates by patient, distinct by (date, source).
        let mut comms: HashMap<i64, Vec<(NaiveDateTime, i64)>> = HashMap::new();
        for r in self.db.rows(&format!("SELECT PatNum,CommDateTime,CommSource FROM commlog WHERE CommType={recall_type} AND PatNum IN ({pats})"), ())? {
            let e = comms.entry(r[0].as_i64()).or_default();
            // PIn.Date keeps the time of day.
            let k = (r[1].as_date_time(), r[2].as_i64());
            if !e.contains(&k) {
                e.push(k);
            }
        }
        if !self.db.rows(&format!("SELECT 1 FROM webschedrecall WHERE PatNum IN ({pats}) LIMIT 1"), ())?.is_empty() {
            return fail("Recall lists with Web Sched notifications are not built yet in this program.");
        }
        let dont_subtract = self.rl_pref_on("BalancesDontSubtractIns")?;
        let max_rem = self.rl_pref_i64("RecallMaxNumberReminders")?;
        let first_days = self.rl_pref_i64("RecallShowIfDaysFirstReminder")?;
        let second_days = self.rl_pref_i64("RecallShowIfDaysSecondReminder")?;
        let use_email = self.rl_pref_on("RecallUseEmailIfHasEmailAddress")?;
        let defs = self.db.select::<Def>("", ())?;
        let def_name = |cat: DefCat, n: i64| if n == 0 { String::new() } else { defs.iter().find(|d| d.category == cat && d.def_num == n).map_or(String::new(), |d| d.item_name.clone()) };
        let today = self.today();
        let mut rows: Vec<TableRow> = vec![];
        for p in &order {
            let list = &by_pat[p];
            let pat = list[0];
            let guar = pat[24].as_i64();
            let dates: Vec<NaiveDateTime> = comms.get(p).map(|v| v.iter().map(|x| x.0).collect()).unwrap_or_default();
            let mut fam_bal = pat[29].as_f64();
            if !dont_subtract {
                fam_bal -= pat[28].as_f64();
            }
            for r in list {
                let due = dv(&r[2]);
                let prev = dv(&r[3]);
                let prev_t = prev.and_hms_opt(0, 0, 0).unwrap();
                let after: Vec<NaiveDateTime> = dates.iter().copied().filter(|d| *d > prev_t).collect();
                let mut distinct = after.clone();
                distinct.sort();
                distinct.dedup();
                let n = distinct.len() as i32;
                let remind = after.iter().copied().max().map_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap(), |t| t.date());
                // DoIncludeRecall.
                if dv(&r[8]) > today {
                    continue;
                }
                let dub = r[7].as_f64();
                if dub > 0.0 && fam_bal > dub {
                    continue;
                }
                if show >= 1 && show < 7 && n != show as i32 - 1 {
                    continue;
                }
                if show == 7 && n < 6 {
                    continue;
                }
                if !show_reminded {
                    let too_many = (n == 1 && (first_days == -1 || remind + chrono::Duration::days(first_days) > today))
                        || (n > 1 && (second_days == -1 || remind + chrono::Duration::days(second_days) > today))
                        || (max_rem > -1 && n as i64 > max_rem);
                    if too_many {
                        continue;
                    }
                }
                let method = pat[22].as_i64();
                let (hm, wk, cell, guar_email, email) = (pat[17].as_str(), pat[18].as_str(), pat[19].as_str(), pat[27].as_str(), pat[20].as_str());
                let contact = match method {
                    2 => format!("Hm:{hm}"),
                    3 => format!("Wk:{wk}"),
                    4 => format!("Cell:{cell}"),
                    8 => format!("Text:{cell}"),
                    5 => if group { guar_email.clone() } else { email.clone() },
                    7 => "Mail".into(),
                    1 => "DoNotCall".into(),
                    6 => "SeeNotes".into(),
                    _ => {
                        if use_email && group && !guar_email.is_empty() {
                            guar_email.clone()
                        } else if use_email && !group && !email.is_empty() {
                            email.clone()
                        } else {
                            format!("Hm:{hm}")
                        }
                    }
                };
                rows.push(TableRow {
                    contact_method: method,
                    age: age(dv(&pat[16]), today),
                    billing_type: def_name(DefCat::BillingTypes, pat[23].as_i64()),
                    carrier_name: r[30].as_str(),
                    contact,
                    last_remind: if remind.year() > 1880 { short_date_raw(remind) } else { String::new() },
                    date_due: due,
                    due_text: if due.year() > 1880 { short_date_raw(due) } else { String::new() },
                    pat_num: *p,
                    l_name: pat[13].as_str(),
                    f_name: pat[14].as_str(),
                    patient_name: name_lf(&pat[13].as_str(), &pat[14].as_str(), &pat[15].as_str(), ""),
                    guarantor: guar,
                    guar_l_name: pat[25].as_str(),
                    guar_f_name: pat[26].as_str(),
                    max_date_due: guar_max.get(&guar).copied().unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap()),
                    note: r[6].as_str(),
                    num_reminders: n,
                    reminders_text: if n > 0 { n.to_string() } else { String::new() },
                    interval: interval_text(r[4].as_i64() as i32),
                    recall_num: r[0].as_i64(),
                    recall_type: r[9].as_str(),
                    recall_type_num: r[11].as_i64(),
                    recall_status: r[5].as_i64(),
                    status_text: def_name(DefCat::RecallUnschedStatus, r[5].as_i64()),
                    web_sched_desc: String::new(),
                });
            }
        }
        crate::dotnet_sort::sort_by(&mut rows, |x, y| compare_rows(x, y, group, sort));
        Ok(rows)
    }

    /// Recalls.GetConflictingPatNums: patients scheduled for the other special type's procedures.
    fn recall_conflicting(&mut self, pat_nums: &[i64]) -> Result<Vec<i64>> {
        let prophy = self.rl_pref_i64("RecallTypeSpecialProphy")?;
        let child = self.rl_pref_i64("RecallTypeSpecialChildProphy")?;
        let perio = self.rl_pref_i64("RecallTypeSpecialPerio")?;
        let types = self.db.select::<RecallType>("ORDER BY Description", ())?;
        let triggers = self.db.select::<RecallTrigger>("", ())?;
        let procs_of = |n: i64| -> Vec<String> { types.iter().find(|t| t.recall_type_num == n).filter(|t| !t.procedures.is_empty()).map(|t| t.procedures.split(',').map(|s| s.to_string()).collect()).unwrap_or_default() };
        let codes: HashMap<String, i64> = self.db.rows("SELECT ProcCode,CodeNum FROM procedurecode", ())?.into_iter().map(|r| (r[0].as_str(), r[1].as_i64())).collect();
        let code_nums = |list: &[String]| -> Vec<i64> { list.join(",").split(',').map(|c| codes.get(c).copied().unwrap_or(0)).collect() };
        // The special active types' procedure strings, then the child prophy codes (Union: distinct).
        let mut parts: Vec<String> = vec![];
        for t in types.iter().filter(|t| triggers.iter().any(|g| g.recall_type_num == t.recall_type_num) && [prophy, child, perio].contains(&t.recall_type_num)) {
            if !parts.contains(&t.procedures) {
                parts.push(t.procedures.clone());
            }
        }
        for c in procs_of(child) {
            if !parts.contains(&c) {
                parts.push(c);
            }
        }
        let practice = if parts.is_empty() || parts.join(",").is_empty() { vec![] } else { code_nums(&parts) };
        if pat_nums.is_empty() || practice.is_empty() {
            return Ok(vec![]);
        }
        let now = self.db.now()?.date();
        let sql = format!(
            "SELECT procedurelog.PatNum,procedurelog.CodeNum,procedurelog.ProcDate FROM procedurelog INNER JOIN appointment ON appointment.AptNum=procedurelog.AptNum \
            WHERE appointment.PatNum IN ({}) AND procedurelog.CodeNum IN ({}) AND procedurelog.ProcStatus=1 AND appointment.AptDateTime>='{} 00:00:00' AND appointment.AptStatus=1",
            pat_nums.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(","),
            practice.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(","),
            now.format("%Y-%m-%d")
        );
        let mut order: Vec<i64> = vec![];
        let mut by_pat: HashMap<i64, Vec<(i64, NaiveDate)>> = HashMap::new();
        for r in self.db.rows(&sql, ())? {
            let p = r[0].as_i64();
            if !by_pat.contains_key(&p) {
                order.push(p);
            }
            by_pat.entry(p).or_default().push((r[1].as_i64(), r[2].as_date()));
        }
        let recalls = self.db.select::<Recall>(&format!("WHERE recall.PatNum IN ({})", pat_nums.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",")), ())?;
        let adult = self.rl_pref_i64("RecallAgeAdult")?;
        let today = self.today();
        let mut out = vec![];
        for p in order {
            let procs = &by_pat[&p];
            let mine: Vec<&Recall> = recalls.iter().filter(|r| r.pat_num == p).collect();
            let Some(pat) = self.db.select_one::<Patient>(p)? else { continue };
            if mine.is_empty() {
                continue;
            }
            let opposite = if mine.iter().any(|r| r.recall_type_num == prophy) {
                let l = procs_of(perio);
                if l.is_empty() { vec![] } else { code_nums(&l) }
            } else {
                let due = procs.iter().map(|x| x.1).max().unwrap();
                let at = if due > today { due } else { today };
                let is_child = pat.birthdate.checked_add_months(chrono::Months::new(adult as u32 * 12)).is_some_and(|d| d > at);
                let t = if is_child { child } else { prophy };
                let l = procs_of(t);
                if l.is_empty() { vec![] } else { code_nums(&l) }
            };
            let on: Vec<i64> = procs.iter().map(|x| x.0).collect();
            if opposite.iter().all(|c| on.contains(c)) {
                out.push(p);
            }
        }
        Ok(out)
    }

    /// CommCreate: the commlog to show (Phone, Sent, the RECALL type, "Recall  reminder.  status" when asked).
    pub fn recall_list_commlog(&mut self, v: &RecallListView, pat_nums: &[i64], include_note: bool) -> Result<CommlogDraft> {
        if pat_nums.is_empty() {
            return fail(if v.rows.is_empty() { "There are no Patients in the table.  Must have at least one." } else { "Please select a patient first." });
        }
        let mut c = Commlog {
            pat_num: pat_nums[0],
            comm_date_time: crate::tasks_edit::client_now(),
            sent_or_received: CommSentOrReceived::Sent,
            mode: CommItemMode::Phone,
            comm_type: self.comm_type_auto("RECALL")?,
            user_num: self.user.user_num,
            ..Default::default()
        };
        if include_note {
            let status = if v.set_status > 0 { v.statuses[v.set_status - 1].item_name.clone() } else { "Status None".to_string() };
            c.note = format!("Recall  reminder.  {status}");
        }
        Ok(CommlogDraft { commlog: c, pat_nums: pat_nums.to_vec() })
    }

    /// Set Status: the recalls chosen get the status (Recalls.UpdateStatus), then the commlog to show.
    pub fn recall_list_set_status(&mut self, v: &mut RecallListView, recall_nums: &[i64]) -> Result<CommlogDraft> {
        let mut pats: Vec<i64> = vec![];
        for n in recall_nums {
            if let Some(r) = self.db.select_one::<Recall>(*n)? {
                pats.push(r.pat_num);
            }
        }
        if recall_nums.is_empty() {
            return self.recall_list_commlog(v, &[], true);
        }
        let new = if v.set_status > 0 { v.statuses[v.set_status - 1].def_num } else { 0 };
        let emailed = self.rl_pref_i64("RecallStatusEmailed")?;
        let texted = self.rl_pref_i64("RecallStatusTexted")?;
        let both = self.rl_pref_i64("RecallStatusEmailedTexted")?;
        for n in recall_nums {
            let Some(r) = self.db.select_one::<Recall>(*n)? else { continue };
            let mut status = new;
            if r.recall_status == status {
                continue;
            }
            if [emailed, texted, both, 0].contains(&status) {
                if r.recall_status == both {
                    continue;
                } else if status == 0 && r.recall_status == emailed {
                    continue;
                } else if (status == emailed && r.recall_status == texted) || (status == texted && r.recall_status == emailed) {
                    status = both;
                }
            }
            self.db.execute(&format!("UPDATE recall SET RecallStatus={status} WHERE RecallNum={n}"), ())?;
        }
        self.recall_list_commlog(v, &pats, true)
    }

    /// The commlog window's OK (FrmCommItem for a new commlog, then the copies for the other patients chosen); the list
    /// is read again whether saved or not.
    pub fn recall_list_commlog_save(&mut self, v: &mut RecallListView, d: &mut CommlogDraft) -> Result<()> {
        let mut c = d.commlog.clone();
        self.db.insert(&mut c)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::CommlogCreate, c.pat_num, "", 0)?;
        for p in d.pat_nums.iter().skip(1) {
            let mut o = d.commlog.clone();
            o.commlog_num = 0;
            o.pat_num = *p;
            self.db.insert(&mut o)?;
        }
        d.commlog = c;
        self.recall_list_fill(v)
    }

    /// After a recall was edited from the list (gridRecalls_CellDoubleClick): a commlog to show when the status, the
    /// disabled fields or the note changed, unless the patient has a recall commlog today.
    pub fn recall_list_after_edit(&mut self, old: &Recall, new: &Recall) -> Result<Option<CommlogDraft>> {
        if old.recall_status == new.recall_status
            && old.is_disabled == new.is_disabled
            && old.disable_until_date == new.disable_until_date
            && old.disable_until_balance == new.disable_until_balance
            && old.note == new.note
        {
            return Ok(None);
        }
        let ty = self.comm_type_auto("RECALL")?;
        let today = self.today();
        if self.db.select::<Commlog>("WHERE PatNum = ?", (old.pat_num,))?.iter().any(|c| c.comm_date_time.date() == today && c.comm_type == ty) {
            return Ok(None);
        }
        let mut note = String::new();
        let mut add = |s: String| {
            if !note.is_empty() {
                note += ",  ";
            }
            note += &s;
        };
        if old.recall_status != new.recall_status {
            if new.recall_status == 0 {
                add("Status None".into());
            } else {
                add(self.db.select_one::<Def>(new.recall_status)?.map(|d| d.item_name).unwrap_or_default());
            }
        }
        if old.disable_until_date != new.disable_until_date && new.disable_until_date.year() > 1880 {
            add(format!("Disabled until {}", short_date_raw(new.disable_until_date)));
        }
        if old.disable_until_balance != new.disable_until_balance && new.disable_until_balance > 0.0 {
            add(format!("Disabled until balance below {}", crate::format::currency(new.disable_until_balance)));
        }
        if old.note != new.note {
            add(new.note.clone());
        }
        note += ".  ";
        let c = Commlog {
            comm_date_time: crate::tasks_edit::client_now(),
            mode: CommItemMode::Phone,
            sent_or_received: CommSentOrReceived::Sent,
            comm_type: ty,
            pat_num: old.pat_num,
            note,
            user_num: self.user.user_num,
            ..Default::default()
        };
        Ok(Some(CommlogDraft { commlog: c, pat_nums: vec![old.pat_num] }))
    }

    /// The Recently Contacted tab (Recalls.GetRecentRecalls, no clinics).
    pub fn recall_list_recent(&mut self, v: &mut RecallListView) -> Result<()> {
        let ok = |t: &str| t.trim().is_empty() || parse_short_date(t).is_some();
        if !ok(&v.remind_from) || !ok(&v.remind_to) {
            return fail("Please fix data entry errors first.");
        }
        let from = parse_short_date(&v.remind_from).unwrap_or(NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        let to = parse_short_date(&v.remind_to);
        let ty = self.comm_type_auto("RECALL")?;
        let cond = |col: &str| match to {
            Some(t) => format!("{col}>='{} 00:00:00' AND {col}<='{} 23:59:59'", from.format("%Y-%m-%d"), t.format("%Y-%m-%d")),
            None => format!("{col}>='{} 00:00:00' AND {col}<='9999-12-31 23:59:59'", from.format("%Y-%m-%d")),
        };
        let sql = format!(
            "SELECT CONCAT(patient.LName,', ',patient.FName) PatientName,patient.PatNum,recallreminder.DateSent,\
            recallreminder.CommMode,patient.BirthDate,COALESCE(recalltype.Description,'') RecallType,COALESCE(definition.ItemName,'') RecallStatus,\
            recall.DateDue,(CASE WHEN recallreminder.ClinicNum=-1 THEN patient.ClinicNum ELSE recallreminder.ClinicNum END) ClinicNum,recall.RecallNum,\
            COALESCE(recallreminder.CommSource,'') CommSource \
            FROM (\
            SELECT webschedrecall.DateTimeSent DateSent,webschedrecall.PatNum,webschedrecall.RecallNum,\
            (CASE WHEN webschedrecall.Source=1 THEN -1 ELSE -2 END) CommMode,webschedrecall.ClinicNum,'1'as CommSource \
            FROM webschedrecall WHERE {} \
            UNION ALL \
            SELECT commlog.CommDateTime DateSent,commlog.PatNum,0 RecallNum,commlog.Mode_ CommMode,-1 ClinicNum,commlog.CommSource \
            FROM commlog WHERE {} AND commlog.CommType={ty}\
            ) recallreminder \
            INNER JOIN patient ON patient.PatNum=recallreminder.PatNum \
            LEFT JOIN recall ON recall.RecallNum=recallreminder.RecallNum \
            LEFT JOIN recalltype ON recalltype.RecallTypeNum=recall.RecallTypeNum \
            LEFT JOIN definition ON definition.DefNum=recall.RecallStatus",
            cond("webschedrecall.DateTimeSent"),
            cond("commlog.CommDateTime")
        );
        let today = self.today();
        struct Rec {
            sent: NaiveDateTime,
            name: String,
            pat: i64,
            age: i32,
            rtype: String,
            rstatus: String,
            due: NaiveDateTime,
            recall: i64,
            source: i64,
            kind: String,
        }
        let modes = ["None", "Email", "Mail", "Phone", "In Person", "Text", "Email and Text", "Phone and Text", "Fax"];
        let list: Vec<Rec> = self
            .db
            .rows(&sql, ())?
            .into_iter()
            .map(|r| {
                let m = r[3].as_i64();
                Rec {
                    sent: r[2].as_date_time(),
                    name: r[0].as_str(),
                    pat: r[1].as_i64(),
                    age: age(r[4].as_date(), today),
                    rtype: r[5].as_str(),
                    rstatus: r[6].as_str(),
                    due: r[7].as_date_time(),
                    recall: r[9].as_i64(),
                    source: r[10].as_str().parse().unwrap_or(0),
                    kind: match m {
                        -2 => "Automatic Web Sched Recall".into(),
                        -1 => "Manual Web Sched Recall".into(),
                        x => modes.get(x as usize).map_or("UNKNOWN".to_string(), |s| s.to_string()),
                    },
                }
            })
            .collect();
        // Group by patient, day sent and source (first appearance order); the last after ordering by has-recall then due.
        let mut keys: Vec<(i64, NaiveDate, i64)> = vec![];
        let mut groups: HashMap<(i64, NaiveDate, i64), Vec<&Rec>> = HashMap::new();
        for r in &list {
            let k = (r.pat, r.sent.date(), r.source);
            if !groups.contains_key(&k) {
                keys.push(k);
            }
            groups.entry(k).or_default().push(r);
        }
        let mut chosen: Vec<&Rec> = keys
            .iter()
            .map(|k| {
                let mut g = groups[k].clone();
                g.sort_by(|a, b| (a.recall > 0).cmp(&(b.recall > 0)).then(a.due.cmp(&b.due)));
                *g.last().unwrap()
            })
            .collect();
        chosen.sort_by(|a, b| a.sent.cmp(&b.sent).then_with(|| cmp_str(&a.name, &b.name)));
        v.recent = chosen
            .into_iter()
            .map(|r| RecentRow {
                pat_num: r.pat,
                cells: vec![
                    date_time_text(r.sent),
                    r.name.clone(),
                    r.kind.clone(),
                    r.age.to_string(),
                    if r.due.year() < 1880 { String::new() } else { short_date_raw(r.due.date()) },
                    r.rtype.clone(),
                    r.rstatus.clone(),
                ],
            })
            .collect();
        Ok(())
    }

    /// The undo tool: how many recall commlogs were made on the day.
    pub fn recall_undo_count(&mut self, date: NaiveDate) -> Result<i64> {
        Ok(self.db.rows(
            &format!("SELECT COUNT(*) FROM commlog WHERE DATE(CommDateTime) = '{}' AND (SELECT ItemValue FROM definition WHERE definition.DefNum=commlog.CommType) ='RECALL'", date.format("%Y-%m-%d")),
            (),
        )?[0][0]
            .as_i64())
    }

    /// The undo tool's OK, after its questions: SecurityAdmin permission, the day's recall commlogs deleted.
    pub fn recall_undo(&mut self, date: NaiveDate) -> Result<()> {
        self.require(EnumPermType::SecurityAdmin)?;
        self.db.execute(
            &format!("DELETE FROM commlog WHERE DATE(CommDateTime) = '{}' AND (SELECT ItemValue FROM definition WHERE definition.DefNum=commlog.CommType) ='RECALL'", date.format("%Y-%m-%d")),
            (),
        )?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::CommlogEdit, 0, "Recall list undo tool ran", 0)
    }

    /// The undo tool's checks before its questions: the date must be valid; true when it is over a week ago.
    pub fn recall_undo_check(&mut self, text: &str) -> Result<(NaiveDate, bool)> {
        let Some(d) = parse_short_date(text) else { return fail("Invalid date") };
        Ok((d, d < self.today() - chrono::Duration::days(7)))
    }
}

/// Provider.GetLongDesc (dental schools hidden: "Abbr- LName, FName").
pub fn long_desc(p: &Provider) -> String {
    let mut s = format!("{}- {}, {}", p.abbr, p.l_name, p.f_name);
    if p.is_hidden {
        s += " (hidden)";
    }
    s
}

/// DateTime.ToString() for en-US.
fn date_time_text(t: NaiveDateTime) -> String {
    let (pm, h) = t.hour12();
    format!("{} {}:{:02}:{:02} {}", t.format("%-m/%-d/%Y"), h, t.minute(), t.second(), if pm { "PM" } else { "AM" })
}

/// Patients.DateToAge.
fn age(b: NaiveDate, today: NaiveDate) -> i32 {
    if b.year() < 1880 {
        return 0;
    }
    if b.month() < today.month() || (b.month() == today.month() && b.day() <= today.day()) {
        today.year() - b.year()
    } else {
        today.year() - b.year() - 1
    }
}

/// A row of GetRecallList for the ASAP list, as its grid reads it.
#[derive(Clone, Debug, Default)]
pub struct AsapRecallRow {
    pub recall_num: i64,
    pub pat_num: i64,
    pub due_text: String,
    pub patient_name: String,
    pub age: i32,
    pub recall_type: String,
    pub interval: String,
    pub reminders_text: String,
    pub last_remind: String,
    pub contact: String,
    pub status_text: String,
    pub note: String,
    pub billing_type: String,
    pub web_sched_desc: String,
}

/// A row of GetRecallList's table.
#[derive(Clone, Debug, Default)]
struct TableRow {
    contact_method: i64,
    age: i32,
    billing_type: String,
    carrier_name: String,
    contact: String,
    last_remind: String,
    date_due: NaiveDate,
    due_text: String,
    pat_num: i64,
    l_name: String,
    f_name: String,
    patient_name: String,
    guarantor: i64,
    guar_l_name: String,
    guar_f_name: String,
    max_date_due: NaiveDate,
    note: String,
    num_reminders: i32,
    reminders_text: String,
    interval: String,
    recall_num: i64,
    recall_type: String,
    recall_type_num: i64,
    recall_status: i64,
    status_text: String,
    web_sched_desc: String,
}

/// RecallComparer.
fn compare_rows(x: &TableRow, y: &TableRow, group: bool, sort: usize) -> Ordering {
    let gs = |r: &TableRow| r.guarantor.to_string();
    if group {
        match sort {
            1 => {
                if x.guarantor != y.guarantor {
                    if x.guar_l_name != y.guar_l_name {
                        return cmp_str(&x.guar_l_name, &y.guar_l_name);
                    }
                    return cmp_str(&x.guar_f_name, &y.guar_f_name);
                }
                Ordering::Equal
            }
            0 => {
                if x.max_date_due != y.max_date_due {
                    return x.max_date_due.cmp(&y.max_date_due);
                }
                if x.guarantor != y.guarantor {
                    return cmp_str(&gs(x), &gs(y));
                }
                x.date_due.cmp(&y.date_due)
            }
            _ => {
                if x.billing_type != y.billing_type {
                    return cmp_str(&x.billing_type, &y.billing_type);
                }
                if x.max_date_due != y.max_date_due {
                    return x.max_date_due.cmp(&y.max_date_due);
                }
                if x.guarantor != y.guarantor {
                    return cmp_str(&gs(x), &gs(y));
                }
                Ordering::Equal
            }
        }
    } else {
        match sort {
            1 => {
                if x.l_name != y.l_name {
                    return cmp_str(&x.l_name, &y.l_name);
                }
                cmp_str(&x.f_name, &y.f_name)
            }
            0 => {
                if x.date_due != y.date_due {
                    return x.date_due.cmp(&y.date_due);
                }
                cmp_str(&x.l_name, &y.l_name)
            }
            _ => {
                if x.billing_type != y.billing_type {
                    return cmp_str(&x.billing_type, &y.billing_type);
                }
                if x.date_due != y.date_due {
                    return x.date_due.cmp(&y.date_due);
                }
                cmp_str(&x.l_name, &y.l_name)
            }
        }
    }
}

impl RecallListView {
    /// SetFamilyColors: with one row chosen, its family's other rows are red (and it too); else none.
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
