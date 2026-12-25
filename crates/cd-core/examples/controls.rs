//! The Other Appointments window's recall scheduling on cdtest, as ControlsRef.exe: recall PAT [OP yyyyMMddHHmm] | family PAT.
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pat: i64 = a[1].parse().unwrap();
    let made = if a[0] == "recall" {
        let slot = if a.len() > 3 { Some((a[2].parse().unwrap(), chrono::NaiveDateTime::parse_from_str(&a[3], "%Y%m%d%H%M").unwrap())) } else { None };
        s.others_schedule_recall(pat, slot)
    } else {
        s.others_schedule_family(pat)
    };
    match made {
        Ok(m) => {
            let jump = if m.scheduled { String::new() } else { m.date.map(cd_core::format::short_date).unwrap_or_default() };
            println!("made {} jump {}", m.apt_nums.len(), jump);
            if let Some(n) = m.notice {
                println!("MSG {n}");
            }
        }
        Err(e) => println!("ERR {}", e.0),
    }
}
