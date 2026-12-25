//! The clinic lookups the setup windows share, printed as ClinicsSetupRef prints 24.3's (read-only).
//!   clinics_setup provs <clinic> | emps <clinic> | period <from> <to> <provs,|-> <emps,|-> <pnotes> <cnotes> <clinic> <showClinic>
//!   | tcm <start> <stop> <clinic> <isAll>
use cd_core::{auth, open, schedule_setup::ScheduleFilter};
use cd_db::Settings;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let ids = |x: &str| if x == "-" { vec![] } else { x.split(',').map(|n| n.parse::<i64>().unwrap()).collect::<Vec<_>>() };
    match a[0].as_str() {
        "provs" => {
            for p in cd_core::clinics_setup::provs_for_clinic(&mut s.db, a[1].parse().unwrap()).unwrap() {
                println!("PROV {} {}", p.prov_num, p.abbr);
            }
        }
        "emps" => {
            for e in cd_core::clinics_setup::emps_for_clinic(&mut s.db, a[1].parse().unwrap(), false, false).unwrap() {
                println!("EMP {} {}", e.employee_num, e.f_name);
            }
        }
        "period" => {
            let d = |x: &str| chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap();
            let f = ScheduleFilter {
                from: cd_core::format::short_date_raw(d(&a[1])),
                to: cd_core::format::short_date_raw(d(&a[2])),
                providers: ids(&a[3]),
                employees: ids(&a[4]),
                practice_notes: a[5] == "1",
                clinic_notes: a[6] == "1",
                clinic_num: a[7].parse().unwrap(),
                show_clinic_schedules: a[8] == "1",
            };
            let (_, table) = s.schedule_period(&f).unwrap();
            for (r, row) in table.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    println!("CELL {r},{c} {}", cell.replace("\r\n", "|"));
                }
            }
        }
        "tcm" => {
            let d = |x: &str| chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap();
            let p = cd_model::PayPeriod { date_start: d(&a[1]), date_stop: d(&a[2]), ..Default::default() };
            let sel = if a[4] == "1" { cd_core::clinics_setup::ALL } else { a[3].parse().unwrap() };
            for r in s.time_manage_rows_for(&p, sel).unwrap() {
                println!("ROW {} {}", r.employee_num, r.note.replace("\r\n", "|"));
            }
        }
        _ => panic!("mode"),
    }
}
