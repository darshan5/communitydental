//! Ortho Auto Claims, Move Subscribers, Patient Status Setter and Telephone Numbers on cdtest, mode for mode with
//! scripts/oracle/ToolsRef2.cs (see there for the modes).
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;
use chrono::NaiveDate;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let today = s.today();
    match a[0].as_str() {
        "phone" => {
            for x in &a[1..] {
                println!("[{}]=[{}]", x, cd_core::setup_provs::phone_reformat(x));
            }
        }
        "phonedb" => {
            let rows = s.db.rows_text("SELECT DISTINCT v FROM (SELECT HmPhone v FROM patient UNION SELECT WkPhone FROM patient UNION SELECT WirelessPhone FROM patient UNION SELECT Phone FROM carrier UNION SELECT ICEPhone FROM patientnote) x ORDER BY v").unwrap();
            for r in rows {
                let v = r[0].as_str();
                println!("[{}]=[{}]", v, cd_core::setup_provs::phone_reformat(&v));
            }
        }
        "statuslist" => {
            let since = NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap();
            let rows = s.status_tool_list(PatientStatus(a[1].parse().unwrap()), since, a[3] == "1", a[4] == "1", a[5] == "1", &[]).unwrap();
            for r in rows {
                println!("{}", r.cells(None).join("|"));
            }
        }
        "statusrun" => {
            let (from, to) = (PatientStatus(a[1].parse().unwrap()), PatientStatus(a[2].parse().unwrap()));
            let nums: Vec<i64> = a[3..].iter().map(|x| x.parse().unwrap()).collect();
            let rows: Vec<_> = s.status_tool_list(from, NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(), true, true, true, &[]).unwrap().into_iter().filter(|r| nums.contains(&r.pat_num)).collect();
            match s.status_tool_run(&rows, from, to) {
                Ok(t) => print!("{}", t.replace("\r\n", "\n")),
                Err(e) => println!("ERR {}", e.0),
            }
        }
        "move" => {
            let (from, into): (i64, i64) = (a[1].parse().unwrap(), a[2].parse().unwrap());
            match s.subscriber_move(from, into) {
                Ok(n) => println!("Count of Subscribers Moved: {n}"),
                Err(e) => println!("ERR {}", e.0.replace("\r\n", "\n")),
            }
        }
        "ortholist" => {
            for r in s.ortho_outstanding().unwrap() {
                let nb = r.date_banding.format("%Y").to_string() == "0001";
                let (pv, cl) = if nb { (String::new(), String::new()) } else { (r.prov_num.to_string(), r.clinic_num.to_string()) };
                println!("{}|{}|{}|{}|{}", r.cells(today, None).join("|"), r.pat_plan_num, r.auto_code_num, pv, cl);
            }
        }
        "orthogen" => {
            let nums: Vec<i64> = a[1..].iter().map(|x| x.parse().unwrap()).collect();
            let rows: Vec<_> = s.ortho_outstanding().unwrap().into_iter().filter(|r| nums.contains(&r.pat_plan_num)).collect();
            match s.ortho_generate(&rows) {
                Ok(g) => println!("{}", g.message.replace("\r\n", "\n")),
                Err(e) => println!("ERR {}", e.0),
            }
        }
        _ => std::process::exit(2),
    }
}
