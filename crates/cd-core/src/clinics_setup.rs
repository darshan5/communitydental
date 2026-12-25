//! Clinic helpers the setup windows share: which providers and employees belong to a clinic, as 24.3's Providers and
//! Employees caches answer (Providers.GetProvsForClinicList, Employees.GetEmpsForClinic).
use crate::Result;
use cd_db::Db;
use cd_model::*;
use std::collections::HashMap;

/// Providers.GetProvsForClinicList: the visible providers not tied to a user restricted elsewhere and not linked only
/// to other clinics, by ItemOrder. Every visible provider without clinics; none for an empty list.
pub fn provs_for_clinics(db: &mut Db, clinic_nums: &[i64]) -> Result<Vec<Provider>> {
    if clinic_nums.is_empty() {
        return Ok(vec![]);
    }
    let all = db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?;
    if !crate::clinics::enabled(db)? {
        return Ok(all);
    }
    let user_clinics = db.select::<UserClinic>("", ())?;
    let mut by_user: HashMap<i64, Vec<i64>> = HashMap::new();
    for uc in &user_clinics {
        by_user.entry(uc.user_num).or_default().push(uc.clinic_num);
    }
    let users = db.select::<Userod>("", ())?;
    let mut prov_users: HashMap<i64, Vec<i64>> = HashMap::new();
    for u in users.iter().filter(|u| u.prov_num > 0) {
        prov_users.entry(u.prov_num).or_default().push(u.user_num);
    }
    let links = db.select::<ProviderClinicLink>("", ())?;
    // ProviderClinicLinks.GetProvsRestrictedToOtherClinics: none for headquarters alone.
    let restricted: Vec<i64> = if clinic_nums.len() == 1 && clinic_nums[0] == 0 {
        vec![]
    } else {
        let here: Vec<i64> = links.iter().filter(|l| clinic_nums.contains(&l.clinic_num)).map(|l| l.prov_num).collect();
        links.iter().filter(|l| !clinic_nums.contains(&l.clinic_num) && !here.contains(&l.prov_num)).map(|l| l.prov_num).collect()
    };
    let empty = vec![];
    Ok(all
        .into_iter()
        .filter(|p| match prov_users.get(&p.prov_num) {
            None => true,
            Some(us) => us.iter().any(|u| by_user.get(u).unwrap_or(&empty).is_empty()) || us.iter().any(|u| by_user.get(u).unwrap_or(&empty).iter().any(|c| clinic_nums.contains(c))),
        })
        .filter(|p| !restricted.contains(&p.prov_num))
        .collect())
}

/// Providers.GetProvsForClinic.
pub fn provs_for_clinic(db: &mut Db, clinic_num: i64) -> Result<Vec<Provider>> {
    provs_for_clinics(db, &[clinic_num])
}

/// Employees.GetEmpsForClinic(clinicNum, isAll, getUnassigned): the visible employees (by FName, LName) by their
/// users' clinics. Every employee without clinics or for clinic 0 with `is_all`.
pub fn emps_for_clinic(db: &mut Db, clinic_num: i64, is_all: bool, get_unassigned: bool) -> Result<Vec<Employee>> {
    let short = db.select::<Employee>("WHERE IsHidden = 0 ORDER BY FName,LName", ())?;
    if !crate::clinics::enabled(db)? || (clinic_num == 0 && is_all) {
        return Ok(short);
    }
    let users = db.select::<Userod>("ORDER BY UserName", ())?;
    let user_clinics = db.select::<UserClinic>("", ())?;
    let mut with_clinic: Vec<Employee> = vec![];
    let mut unassigned: Vec<Employee> = vec![];
    for e in &short {
        let mine: Vec<&Userod> = users.iter().filter(|u| u.employee_num == e.employee_num).collect();
        if mine.is_empty() {
            unassigned.push(e.clone());
            continue;
        }
        for u in mine {
            if u.clinic_num == 0 {
                unassigned.push(e.clone());
                continue;
            }
            let ucs: Vec<i64> = user_clinics.iter().filter(|x| x.user_num == u.user_num).map(|x| x.clinic_num).collect();
            if ucs.is_empty() {
                unassigned.push(e.clone());
                with_clinic.push(e.clone());
            } else if ucs.contains(&clinic_num) {
                with_clinic.push(e.clone());
            }
        }
    }
    let distinct = |v: Vec<Employee>| -> Vec<Employee> {
        let mut seen = vec![];
        v.into_iter().filter(|e| if seen.contains(&e.employee_num) { false } else { seen.push(e.employee_num); true }).collect()
    };
    if get_unassigned {
        // Union, then OrderBy(GetNameFL) (stable).
        let mut u = distinct(unassigned.into_iter().chain(with_clinic).collect());
        u.sort_by(|a, b| name_fl(a).cmp(&name_fl(b)));
        return Ok(u);
    }
    if clinic_num == 0 {
        return Ok(distinct(unassigned));
    }
    Ok(distinct(with_clinic))
}

/// Employees.GetNameFL.
pub fn name_fl(e: &Employee) -> String {
    let mut s = e.f_name.clone();
    if !e.middle_i.is_empty() {
        s += &format!(" {}", e.middle_i);
    }
    s + " " + &e.l_name
}

/// The "All" choice of a clinic picker.
pub const ALL: i64 = -2;

/// ComboBoxClinicPicker's list and starting pick: "All" first when asked, headquarters (named `hq_desc`) when the
/// user may see it and the picker includes it, then the user's clinics in cache order. The pick is the current
/// clinic, or with headquarters current: headquarters when listed, else All, else nothing (-1).
pub fn picker(db: &mut Db, user: &Userod, include_all: bool, include_unassigned: bool, hq_desc: &str) -> Result<(Vec<(i64, String)>, i64)> {
    let mut out = vec![];
    if include_all {
        out.push((ALL, "All".to_string()));
    }
    let mine = crate::clinics::for_user(db, user, true)?;
    if include_unassigned && mine.iter().any(|c| c.clinic_num == 0) {
        out.push((0, hq_desc.to_string()));
    }
    out.extend(mine.into_iter().filter(|c| c.clinic_num != 0).map(|c| (c.clinic_num, c.abbr)));
    let cur = crate::clinics::current();
    let sel = if cur == 0 {
        if include_unassigned { 0 } else if include_all { ALL } else { -1 }
    } else {
        cur
    };
    Ok((out, sel))
}
