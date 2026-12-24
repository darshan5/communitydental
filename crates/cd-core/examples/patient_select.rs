//! Prints the Select Patient grid with every available column for every patient, by PatNum, to compare with 24.3
//! (scripts/oracle/PatSelRef.cs). Reads only: the session is made without logging on, so nothing is written.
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
