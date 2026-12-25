//! Prints the Select Patient grid with every available column for every patient, by PatNum, to compare with 24.3
//! (scripts/oracle/PatSelRef.cs). Reads only: the session is made without logging on, so nothing is written.
//! `search <file>`: each line is one search (tab-separated key=value, as PatSelRef's search mode reads them); prints the
//! patients found in order with the search-dependent cells.
use cd_core::patient_select::PatSelColumn;
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

const COLUMNS: &[&str] = &[
    "LastName", "First Name", "MI", "Pref Name", "Age", "SSN", "Hm Phone", "Wk Phone", "PatNum", "ChartNum", "Address", "Status", "Bill Type", "City",
    "State", "Pri Prov", "Birthdate", "Site", "Email", "Clinic", "Wireless Ph", "Sec Prov", "LastVisit", "NextVisit", "Invoice Number", "Specialty",
    "Ward", "AdmitDate", "DischargeDate",
];

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    let user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.select::<UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    s.user = user;
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 2 && args[1] == "search" {
        search(&mut s, &args[2]);
        return;
    }
    let pats = s.db.select::<Patient>("ORDER BY PatNum", ()).unwrap();
    let cols: Vec<PatSelColumn> = COLUMNS.iter().map(|c| PatSelColumn { internal_name: c.to_string(), heading: c.to_string(), width: 0 }).collect();
    // 24.3 looks up visits 40 patients at a time; the cells do not depend on the batch.
    for chunk in pats.chunks(40) {
        let g = s.patient_select_fill(cols.clone(), chunk).unwrap();
        for r in g.rows {
            println!("{}", r.join("\t"));
        }
    }
}

fn search(s: &mut Session, file: &str) {
    use cd_core::patient_select::PatSearch;
    let cols: Vec<PatSelColumn> = ["PatNum", "LastName", "First Name", "Invoice Number", "LastVisit", "NextVisit", "Specialty"]
        .iter()
        .map(|c| PatSelColumn { internal_name: c.to_string(), heading: c.to_string(), width: 0 })
        .collect();
    for line in std::fs::read_to_string(file).unwrap().lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let a: std::collections::HashMap<&str, &str> = line.split('\t').filter_map(|kv| kv.split_once('=')).collect();
        let g = |k: &str| a.get(k).copied().unwrap_or("").to_string();
        let q = PatSearch {
            do_limit: g("limit") != "0",
            l_name: g("lname"),
            f_name: g("fname"),
            phone: g("phone"),
            address: g("address"),
            hide_inactive: g("inactive") != "1",
            city: g("city"),
            state: g("state"),
            ssn: g("ssn"),
            pat_num: g("patnum"),
            chart_number: g("chart"),
            billing_type: g("bill").parse().unwrap_or(0),
            guar_only: g("guar") == "1",
            show_archived: g("archived") == "1",
            birthdate: g("birth"),
            site_num: g("site").parse().unwrap_or(0),
            subscriber_id: g("sub"),
            email: g("email"),
            country: g("country"),
            reg_key: g("regkey"),
            clinic_nums: g("clinics"),
            invoice_number: g("invoice"),
            initial_pat_num: g("initial").parse().unwrap_or(0),
            show_merged: g("merged") != "0",
            has_specialty: g("spec") == "1",
            has_next_last_visit: g("visits") == "1",
            page_num: g("page").parse().unwrap_or(1),
        };
        let found = s.patient_search(&q).unwrap();
        println!("## {line} -> {}", found.patients.len());
        let do_visits = q.do_limit && q.has_next_last_visit;
        let grid = s.patient_select_fill_cols(cols.clone(), &found, do_visits).unwrap();
        for mut r in grid.rows {
            if !q.has_specialty {
                r[6].clear();
            }
            println!("{}", r.join("\t"));
        }
    }
}
