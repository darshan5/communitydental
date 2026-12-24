//! The time card's edit windows on cdtest (to compare with the reference program), same arguments as its tcedit mode.
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let r: Result<(), cd_core::Error> = (|| {
            match f[0] {
                "ce" | "cedel" => {
                    let (mut v, mut fl) = s.clock_event_open(f[1].parse().unwrap())?;
                    if f[0] == "cedel" {
                        return s.clock_event_delete(&v);
                    }
                    // The boxes in 24.3's order, each firing its TextChanged when it changes.
                    if fl.displayed1 != f[2] {
                        fl.displayed1 = f[2].into();
                        s.clock_event_typed(&mut v, &mut fl)?;
                    }
                    if fl.displayed2 != f[3] {
                        fl.displayed2 = f[3].into();
                        s.clock_event_typed(&mut v, &mut fl)?;
                    }
                    fl.status = f[4].parse().unwrap();
                    for (k, val) in [(5, f[5]), (6, f[6]), (7, f[7]), (8, f[8])] {
                        let slot = match k {
                            5 => &mut fl.adjust,
                            6 => &mut fl.overtime,
                            7 => &mut fl.rate2,
                            _ => &mut fl.rate3,
                        };
                        if slot != val {
                            *slot = val.into();
                            if k >= 7 {
                                s.clock_event_rate_typed(&mut v, &mut fl, k == 7)?;
                            } else {
                                s.clock_event_typed(&mut v, &mut fl)?;
                            }
                        }
                    }
                    fl.note = f[9].into();
                    s.clock_event_save(&mut v, &fl)
                }
                _ => {
                    let (mut v, mut fl) = if let Some(rest) = f[1].strip_prefix("new:") {
                        let p: Vec<&str> = rest.split(':').collect();
                        let d = chrono::NaiveDate::parse_from_str(p[1], "%Y-%m-%d").unwrap();
                        let ta = cd_model::TimeAdjust { employee_num: p[0].parse().unwrap(), time_entry: d.and_hms_opt(0, 0, 0).unwrap(), ..Default::default() };
                        s.time_adjust_view(ta, true)?
                    } else {
                        let ta = s.db.select_one::<cd_model::TimeAdjust>(f[1].parse::<i64>().unwrap())?.unwrap();
                        s.time_adjust_view(ta, false)?
                    };
                    if f[0] == "tadel" {
                        return s.time_adjust_delete(&v);
                    }
                    fl.time_entry = f[2].into();
                    fl.hours = f[3].into();
                    fl.overtime = f[4] == "Y";
                    fl.auto = f[5] == "Y";
                    fl.unpaid_leave = f[6] == "Y";
                    fl.pto_def = f[7].parse().unwrap();
                    fl.note = f[8].into();
                    s.time_adjust_save(&mut v, &fl)
                }
            }
        })();
        match r {
            Ok(()) => println!("ok {a}"),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
