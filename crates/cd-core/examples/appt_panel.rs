//! The Appointments module's right-hand panel as D:\Code\test\opendental\scripts\oracle\ApptPanelRef.cs runs it in
//! 24.3 (cdtest only), with the same output.
//!   wait                                        rows: patName, FName, LName, OpNum, and the three WaitingRmName forms
//!   provsched | empsched <start> <end>          rows: name, schedule, note
//!   lab <start> <end>                           text and Y when not received
//!   goal <view> <start> <end>                   text
//!   prod <view> <start> <end> <ops|-> <provs|-> text (the visible operatories and provider bars)
//!   setconf <apt> <def>                         OK (rows compared from the database)
//!   statuses                                    rows: DefNum, ItemValue
use cd_core::open;
use cd_db::Settings;
use cd_model::EnumWaitingRmName;

fn esc(s: &str) -> String {
    s.replace('\r', "\\r").replace('\n', "\\n")
}

fn nums(a: &str) -> Vec<i64> {
    if a == "-" {
        vec![]
    } else {
        a.split(',').map(|x| x.parse().unwrap()).collect()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<cd_model::Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups: Vec<i64> = db.select::<cd_model::UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    let mut s = cd_core::Session { db, user, groups, today_override: None };
    let a: Vec<&str> = args.iter().map(|x| x.as_str()).collect();
    let date = |t: &str| cd_core::format::parse_short_date(t).unwrap_or(chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap());
    match a[0] {
        "wait" => {
            for r in s.waiting_room(cd_core::tasks_edit::client_now()).unwrap() {
                let forms = [EnumWaitingRmName::LastFirst, EnumWaitingRmName::FirstLastI, EnumWaitingRmName::First].map(|f| cd_core::Session::waiting_name(&r, f));
                let cells = [r.pat_name.clone(), r.f_name.clone(), r.l_name.clone(), r.op_num.to_string(), forms[0].clone(), forms[1].clone(), forms[2].clone()];
                println!("{}", cells.iter().map(|c| esc(c)).collect::<Vec<_>>().join("\t"));
            }
        }
        "provsched" | "empsched" => {
            let rows = if a[0] == "provsched" { s.prov_sched_rows(date(a[1]), date(a[2])) } else { s.emp_sched_rows(date(a[1]), date(a[2])) }.unwrap();
            for r in rows {
                println!("{}\t{}\t{}", esc(&r.name), esc(&r.schedule), esc(&r.note));
            }
        }
        "lab" => {
            let (t, red) = s.lab_summary(date(a[1]), date(a[2])).unwrap();
            println!("{t}\t{}", if red { "Y" } else { "N" });
        }
        "goal" => println!("{}", s.daily_production_goal(a[1].parse().unwrap(), date(a[2]), date(a[3])).unwrap()),
        "prod" => println!("{}", s.daily_production(a[1].parse().unwrap(), &nums(a[4]), &nums(a[5]), date(a[2]), date(a[3])).unwrap()),
        "setconf" => match s.appt_panel_set_confirmed(a[1].parse().unwrap(), a[2].parse().unwrap()) {
            Ok(()) => println!("OK"),
            Err(e) => println!("{}", e.0),
        },
        "statuses" => {
            for (n, v) in s.confirm_statuses().unwrap() {
                println!("{n}\t{}", esc(&v));
            }
        }
        _ => panic!("unknown mode"),
    }
}
