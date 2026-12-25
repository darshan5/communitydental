//! Billing and tasks with clinics on: the billing filters saved per clinic (clinicpref rows, FormBillingOptions'
//! RefreshClinicPrefs and ClinicPrefs.Sync), the billing clinic picker, and the task filters by clinic or region
//! (UserControlTasks.SetFiltersToDefault, TaskLists.BuildFilterJoins/BuildFilterWhereClause and
//! Tasks.BuildFilterJoins/BuildFilterWhereClause).
use crate::Result;
use cd_db::Db;
use cd_model::*;
use std::collections::BTreeMap;

/// How a billing filter preference is stored (PrefNameAttribute.ValueType), for the ones a clinic has not saved yet.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Bool,
    Str,
    Int,
}

/// FormBillingOptions.RefreshClinicPrefs' list, in its order.
const BILLING_PREFS: [(&str, Kind); 14] = [
    ("BillingIncludeChanged", Kind::Bool),
    ("BillingSelectBillingTypes", Kind::Str),
    ("BillingAgeOfAccount", Kind::Str),
    ("BillingDaysExcludeInsPending", Kind::Int),
    ("BillingExcludeBadAddresses", Kind::Bool),
    ("BillingExcludeInactive", Kind::Bool),
    ("BillingExcludeNegative", Kind::Bool),
    ("BillingExcludeInsPending", Kind::Bool),
    ("BillingExcludeIfUnsentProcs", Kind::Bool),
    ("BillingExcludeLessThan", Kind::Str),
    ("BillingIgnoreInPerson", Kind::Bool),
    ("BillingShowTransSinceBalZero", Kind::Bool),
    ("BillingDefaultsNote", Kind::Str),
    ("BillingSelectInsFilingCodes", Kind::Str),
];

pub fn billing_pref_names() -> Vec<&'static str> {
    BILLING_PREFS.iter().map(|(n, _)| *n).collect()
}

/// PrefC.GetBool as POut.Bool writes it.
fn pref_bool_text(v: &str) -> String {
    if matches!(v.trim(), "1" | "true" | "True") { "1".into() } else { "0".into() }
}

/// The clinics' saved billing filters: (as read, as filled in). Clinics that have any of them get the missing ones
/// from the preference table (RefreshClinicPrefs), as rows not yet in the database (ClinicPrefNum 0).
pub fn billing_clinic_prefs(db: &mut Db) -> Result<(BTreeMap<i64, Vec<ClinicPref>>, BTreeMap<i64, Vec<ClinicPref>>)> {
    let names: Vec<String> = BILLING_PREFS.iter().map(|(n, _)| format!("'{n}'")).collect();
    // ClinicPrefs.GetWhere reads the cache, which is in table order.
    let rows = db.select::<ClinicPref>(&format!("WHERE PrefName IN ({}) ORDER BY ClinicPrefNum", names.join(",")), ())?;
    let mut old: BTreeMap<i64, Vec<ClinicPref>> = BTreeMap::new();
    for r in rows {
        old.entry(r.clinic_num).or_default().push(r);
    }
    let mut new = old.clone();
    for (clinic, list) in new.iter_mut() {
        for (name, kind) in BILLING_PREFS {
            if list.iter().any(|p| p.pref_name == name) {
                continue;
            }
            let v = db.pref(name)?.unwrap_or_default();
            let value = match kind {
                Kind::Bool => pref_bool_text(&v),
                Kind::Str => v,
                Kind::Int => v.trim().parse::<i32>().unwrap_or(0).to_string(),
            };
            list.push(ClinicPref { clinic_pref_num: 0, clinic_num: *clinic, pref_name: name.to_string(), value_string: value });
        }
    }
    Ok((old, new))
}

/// The value one clinic saved, from the filled-in map.
pub fn clinic_value(map: &BTreeMap<i64, Vec<ClinicPref>>, clinic: i64, name: &str) -> Option<String> {
    map.get(&clinic)?.iter().find(|p| p.pref_name == name).map(|p| p.value_string.clone())
}

/// ClinicPrefCrud.Sync: inserts, then updates of changed rows, then deletes, walking both lists by ClinicPrefNum.
/// True when anything was written.
pub fn sync_clinic_prefs(db: &mut Db, new: &[ClinicPref], old: &[ClinicPref]) -> Result<bool> {
    let mut new = new.to_vec();
    let mut old = old.to_vec();
    crate::dotnet_sort::sort_by(&mut new, |a, b| a.clinic_pref_num.cmp(&b.clinic_pref_num));
    crate::dotnet_sort::sort_by(&mut old, |a, b| a.clinic_pref_num.cmp(&b.clinic_pref_num));
    let (mut ins, mut upd, mut del) = (vec![], vec![], vec![]);
    let (mut i, mut j) = (0, 0);
    while i < new.len() || j < old.len() {
        match (new.get(i), old.get(j)) {
            (Some(n), None) => {
                ins.push(n.clone());
                i += 1;
            }
            (None, Some(o)) => {
                del.push(o.clinic_pref_num);
                j += 1;
            }
            (Some(n), Some(o)) if n.clinic_pref_num < o.clinic_pref_num => {
                ins.push(n.clone());
                i += 1;
            }
            (Some(n), Some(o)) if n.clinic_pref_num > o.clinic_pref_num => {
                del.push(o.clinic_pref_num);
                j += 1;
            }
            (Some(n), Some(o)) => {
                upd.push((n.clone(), o.clone()));
                i += 1;
                j += 1;
            }
            (None, None) => break,
        }
    }
    let mut changed = 0;
    for mut p in ins {
        db.insert(&mut p)?;
        changed += 1;
    }
    for (n, o) in upd {
        if db.update(&n, &o)? {
            changed += 1;
        }
    }
    if !del.is_empty() {
        let list = del.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        changed += db.execute(&format!("DELETE FROM clinicpref WHERE ClinicPrefNum IN ({list})"), ())? as usize;
    }
    Ok(changed > 0)
}

// ---------------------------------------------------------------------------------------------------------------
// Task filters.

/// The filter UserControlTasks keeps: clinics and regions ({0} meaning headquarters / no filter).
#[derive(Clone, Debug, PartialEq)]
pub struct TaskFilter {
    pub clinics: Vec<i64>,
    pub regions: Vec<i64>,
    /// FrmTaskFilter's dates (none: not filtering by date) and patient.
    pub date_start: Option<chrono::NaiveDate>,
    pub date_end: Option<chrono::NaiveDate>,
    pub pat_num: i64,
}

impl Default for TaskFilter {
    fn default() -> Self {
        TaskFilter { clinics: vec![0], regions: vec![0], date_start: None, date_end: None, pat_num: 0 }
    }
}

fn global_filter(db: &mut Db) -> Result<EnumTaskFilterType> {
    Ok(EnumTaskFilterType(db.pref("TasksGlobalFilterType")?.unwrap_or_default().trim().parse().unwrap_or(0)))
}

/// The current clinic's region (0 for headquarters or none).
pub fn current_region(db: &mut Db) -> Result<i64> {
    let cur = crate::clinics::current();
    if cur == 0 {
        return Ok(0);
    }
    Ok(db.select_one::<Clinic>(cur)?.map_or(0, |c| c.region))
}

/// SetFiltersToDefault: the list's own filter type (or the global one), none at headquarters, downgraded when clinics
/// are off or no regions exist. Dates and patient cleared.
pub fn task_filter_default(db: &mut Db, list: Option<&TaskList>) -> Result<(EnumTaskFilterType, TaskFilter)> {
    let mut t = list.map_or(EnumTaskFilterType::Default, |l| l.global_task_filter_type);
    if crate::clinics::current() == 0 {
        t = EnumTaskFilterType::None;
    }
    if t == EnumTaskFilterType::Default {
        t = global_filter(db)?;
    }
    if !crate::clinics::enabled(db)? {
        t = EnumTaskFilterType::None;
    } else if t == EnumTaskFilterType::Region && db.rows("SELECT COUNT(*) FROM definition WHERE Category=? AND IsHidden=0", (DefCat::Regions.0,))?[0][0].as_i64() == 0 {
        t = EnumTaskFilterType::None;
    }
    let mut f = TaskFilter::default();
    match t {
        EnumTaskFilterType::Clinic => f.clinics = vec![crate::clinics::current()],
        EnumTaskFilterType::Region => f.regions = vec![current_region(db)?],
        _ => {}
    }
    Ok((t, f))
}

/// TaskLists.BuildFilterJoins: the joins for the new-task counts when filtering by the current clinic.
pub fn tasklist_filter_joins(db: &mut Db, clinic: i64) -> Result<String> {
    if global_filter(db)? == EnumTaskFilterType::Disabled || clinic == 0 || !crate::clinics::enabled(db)? {
        return Ok(String::new());
    }
    Ok(format!(
        " LEFT JOIN patient ON task.ObjectType={} AND task.KeyNum=patient.PatNum  INNER JOIN tasklist tasklistfortask ON task.TaskListNum=tasklistfortask.TaskListNum  LEFT JOIN appointment ON task.ObjectType={} AND task.KeyNum=appointment.AptNum ",
        TaskObjectType::Patient.0,
        TaskObjectType::Appointment.0
    ))
}

/// TaskLists.BuildFilterWhereClause: the new-task counts kept to the tasks the list's filter shows for the current
/// clinic or its region.
pub fn tasklist_filter_where(db: &mut Db, user: &Userod, clinic: i64, region: i64) -> Result<String> {
    let global = global_filter(db)?;
    if global == EnumTaskFilterType::Disabled || (clinic == 0 && region == 0) || !crate::clinics::enabled(db)? {
        return Ok(String::new());
    }
    let mine = crate::clinics::all_for_user(db, user)?;
    let mut clinics = vec![0i64];
    if mine.iter().any(|c| c.clinic_num == clinic) {
        clinics.push(clinic);
    }
    let mut in_region = vec![0i64];
    in_region.extend(mine.iter().filter(|c| c.region == region).map(|c| c.clinic_num));
    let s = |v: &[i64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
    let (sc, sr) = (s(&clinics), s(&in_region));
    let default_part = match global {
        EnumTaskFilterType::Clinic => format!(" AND (patient.ClinicNum IN ({sc}) OR appointment.ClinicNum IN ({sc}))"),
        EnumTaskFilterType::Region => format!(" AND (patient.ClinicNum IN ({sr}) OR appointment.ClinicNum IN ({sr}))"),
        _ => String::new(),
    };
    let by_default = format!("(tasklistfortask.GlobalTaskFilterType IN ({},{}){default_part}) ", EnumTaskFilterType::Disabled.0, EnumTaskFilterType::Default.0);
    let by_none = format!("(tasklistfortask.GlobalTaskFilterType={})", EnumTaskFilterType::None.0);
    let by_clinic = format!("(tasklistfortask.GlobalTaskFilterType={} AND (patient.ClinicNum IN ({sc}) OR appointment.ClinicNum IN ({sc}))) ", EnumTaskFilterType::Clinic.0);
    let by_region = format!("(tasklistfortask.GlobalTaskFilterType={} AND (patient.ClinicNum IN ({sr}) OR appointment.ClinicNum IN ({sr}))) ", EnumTaskFilterType::Region.0);
    let no_clinic = "((patient.ClinicNum IS NULL) AND (appointment.ClinicNum IS NULL))";
    Ok(format!(" AND ({by_default} OR {by_none} OR {by_clinic} OR {by_region}OR {no_clinic}) "))
}

/// Tasks.BuildFilterJoins: the patient (when the query has none) and appointment joins when filtering.
pub fn task_filter_joins(db: &mut Db, has_patient_join: bool, f: Option<&TaskFilter>) -> Result<String> {
    if global_filter(db)? == EnumTaskFilterType::Disabled || !crate::clinics::enabled(db)? {
        let none = match f {
            None => true,
            Some(_) => false,
        };
        if none {
            return Ok(String::new());
        }
    }
    let mut s = String::new();
    if !has_patient_join {
        s += &format!(" LEFT JOIN patient ON task.ObjectType={} AND task.KeyNum=patient.PatNum ", TaskObjectType::Patient.0);
    }
    s += &format!(" LEFT JOIN appointment ON task.ObjectType={} AND task.KeyNum=appointment.AptNum ", TaskObjectType::Appointment.0);
    Ok(s)
}

/// Tasks.BuildFilterWhereClause: the clinic or region filter (headquarters seeing every clinic the user may), then
/// the dates and the patient.
pub fn task_filter_where(db: &mut Db, user: &Userod, f: Option<&TaskFilter>) -> Result<String> {
    if user.user_num == 0 {
        return Ok(String::new());
    }
    let empty = TaskFilter { clinics: vec![], regions: vec![], date_start: None, date_end: None, pat_num: 0 };
    let f = f.unwrap_or(&empty);
    let mine = crate::clinics::all_for_user(db, user)?;
    let mut nums = vec![0i64];
    let hq_clinic = f.clinics.len() == 1 && f.clinics[0] == 0;
    let hq_region = f.regions.len() == 1 && f.regions[0] == 0;
    if !f.clinics.is_empty() && !hq_clinic {
        nums.extend(mine.iter().filter(|c| f.clinics.contains(&c.clinic_num)).map(|c| c.clinic_num));
    } else if !f.regions.is_empty() && !hq_region {
        nums.extend(mine.iter().filter(|c| f.regions.contains(&c.region)).map(|c| c.clinic_num));
    } else if hq_clinic && hq_region {
        nums.extend(mine.iter().map(|c| c.clinic_num));
    }
    let mut out = String::new();
    if nums.len() > 1 {
        let k = nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        out += &format!(" AND (patient.ClinicNum IN ({k}) OR appointment.ClinicNum IN ({k}) OR ((patient.ClinicNum IS NULL) AND (appointment.ClinicNum IS NULL))) ");
    }
    if f.date_start.is_some() || f.date_end.is_some() {
        let start = f.date_start.unwrap_or(chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
        let end = match f.date_end {
            None => chrono::NaiveDate::from_ymd_opt(9999, 12, 31).unwrap(),
            Some(d) => d + chrono::Duration::days(1),
        };
        let d = |x: chrono::NaiveDate| x.format("'%Y-%m-%d'").to_string();
        out += &format!(
            " AND (appointment.AptDateTime BETWEEN{} AND {} OR (appointment.AptDateTime IS NULL AND task.DateTimeEntry BETWEEN{} AND {})) ",
            d(start),
            d(end),
            d(start),
            d(end)
        );
    }
    if f.pat_num != 0 {
        out += &format!(" AND (patient.PatNum={} OR appointment.PatNum={}) ", f.pat_num, f.pat_num);
    }
    Ok(out)
}

/// FrmTaskFilter's lists: the user's clinics (hidden included) and the regions they are in.
pub fn task_filter_choices(db: &mut Db, user: &Userod) -> Result<(Vec<(i64, String)>, Vec<(i64, String)>)> {
    let mine = crate::clinics::all_for_user(db, user)?;
    let clinics = mine.iter().map(|c| (c.clinic_num, c.abbr.clone())).collect();
    let mut region_nums: Vec<i64> = vec![];
    for c in &mine {
        if !region_nums.contains(&c.region) {
            region_nums.push(c.region);
        }
    }
    // Defs.GetDefs: the definitions asked for, in the category's order.
    let defs = db.select::<Def>("WHERE Category = ? ORDER BY ItemOrder", (DefCat::Regions.0,))?;
    let regions = defs.into_iter().filter(|d| region_nums.contains(&d.def_num)).map(|d| (d.def_num, d.item_name)).collect();
    Ok((clinics, regions))
}

/// The tree label's filter text (FillTree): the clinics or regions chosen, then Today / Tomorrow / the dates.
pub fn task_filter_text(db: &mut Db, f: &TaskFilter, today: chrono::NaiveDate) -> Result<String> {
    let hq_clinic = f.clinics.len() == 1 && f.clinics[0] == 0;
    let hq_region = f.regions.len() == 1 && f.regions[0] == 0;
    let mut text = String::new();
    if !f.clinics.is_empty() && !hq_clinic {
        let mut names = vec![];
        for c in &f.clinics {
            names.push(crate::clinics::abbr(db, *c)?);
        }
        text += &names.join(",");
    } else if !f.regions.is_empty() && !hq_region {
        let defs = db.select::<Def>("WHERE Category = ?", (DefCat::Regions.0,))?;
        text += &f.regions.iter().map(|r| defs.iter().find(|d| d.def_num == *r).map_or(String::new(), |d| d.item_name.clone())).collect::<Vec<_>>().join(",");
    }
    let push = |text: &mut String, s: &str| {
        if !text.is_empty() {
            text.push_str(", ");
        }
        text.push_str(s);
    };
    let sd = crate::format::short_date_raw;
    match (f.date_start, f.date_end) {
        (Some(a), Some(b)) if a == today && b == today => push(&mut text, "Today"),
        (Some(a), Some(b)) if a == today + chrono::Duration::days(1) && b == a => push(&mut text, "Tomorrow"),
        (Some(a), Some(b)) => push(&mut text, &format!("{}-{}", sd(a), sd(b))),
        (Some(a), None) => push(&mut text, &format!("Starting {}", sd(a))),
        (None, Some(b)) => push(&mut text, &format!("Through {}", sd(b))),
        (None, None) => {}
    }
    if f.pat_num != 0 {
        if let Some(p) = db.select_one::<Patient>(f.pat_num)? {
            push(&mut text, &crate::format::name_lf(&p.l_name, &p.f_name, &p.preferred, &p.middle_i));
        }
    }
    Ok(text)
}
