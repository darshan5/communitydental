//! The appointment openings search, for comparing with 24.3 (scripts/oracle/ApptSearchRef.cs, same arguments and
//! output). cdtest only (CD_TEST_DB may name another test database).
use cd_core::appt_search::SearchArgs;
use chrono::NaiveDate;

fn nums(a: &str) -> Vec<i64> {
    if a == "-" {
        vec![]
    } else {
        a.split(',').map(|x| x.parse().unwrap()).collect()
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let db_name = std::env::var("CD_TEST_DB").unwrap_or_else(|_| "cdtest".into());
    assert!(db_name != "demo", "never the demo database");
    let settings = cd_db::Settings { server: "127.0.0.1".into(), database: db_name, user: "root".into(), password: String::new() };
    let mut db = cd_core::open(&settings).unwrap();
    let user = db.select::<cd_model::Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups: Vec<i64> = db.select::<cd_model::UserGroupAttach>("WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|x| x.user_group_num).collect();
    let mut s = cd_core::Session { db, user, groups, today_override: None };
    let d = |x: &str| NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap();
    let mut args = SearchArgs {
        apt_num: a[1].parse().unwrap(),
        date_start: d(&a[2]),
        date_end: d(&a[3]),
        prov_nums: nums(&a[4]),
        op_nums: nums(&a[5]),
        clinic_nums: nums(&a[6]),
        before_ms: a[7].parse().unwrap(),
        after_ms: a[8].parse().unwrap(),
        blockout_types: if a[9] == "-" { None } else { Some(nums(&a[9])) },
        ..Default::default()
    };
    let r = if a[0] == "results" {
        args.has_prov_and_blockout = a[10] == "1";
        args.result_count = a[11].parse().unwrap();
        args.for_make_recall = a[12] == "1";
        s.appt_search_results(&args)
    } else {
        args.result_count = a[10].parse().unwrap();
        s.appt_search_blockout_and_provider(&args)
    };
    match r {
        Ok(list) => {
            for o in list {
                println!("{}\t{}\t{}\t{}", o.date_time.format("%Y-%m-%d %H:%M"), o.prov_num, o.clinic_num, o.op_num);
            }
        }
        Err(e) => println!("ERROR\t{}", e.0),
    }
}
