//! Schedule clear, paste and repeat on cdtest (to compare with the reference program); same argument as its schedcopy mode.
use cd_core::schedule_setup::{PasteStep, SchedClip, ScheduleFilter};
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().collect();
    let f: Vec<&str> = a[2].split('|').collect();
    let d = |x: &str| chrono::NaiveDate::parse_from_str(x, "%Y-%m-%d").unwrap();
    let ids = |x: &str| -> Vec<i64> { if x == "-" { vec![] } else { x.split(',').map(|n| n.parse().unwrap()).collect() } };
    let from = d(f[0]);
    let mode: u8 = f[1].parse().unwrap();
    let filt = ScheduleFilter { from: String::new(), to: String::new(), providers: ids(f[2]), employees: ids(f[3]), practice_notes: f[4] == "Y", ..Default::default() };
    let (row, col): (usize, usize) = (f[8].parse().unwrap(), f[9].parse().unwrap());
    if f[5] == "clear" {
        if let Some(q) = s.schedule_clear_week(&filt, from, mode, row, false).unwrap() {
            println!("q {q}");
        }
        s.schedule_clear_week(&filt, from, mode, row, true).unwrap();
        println!("cleared");
        return;
    }
    let clip = SchedClip { start: d(f[6]), end: d(f[7]) };
    let repeat = f[5].strip_prefix("repeat:").map(|n| n.parse().unwrap());
    let mut answered = 0;
    loop {
        match s.schedule_paste(clip, &filt, from, mode, row, col, repeat, f[10] == "Y", f[11] == "Y", answered).unwrap() {
            PasteStep::Ask(q, step) => {
                println!("q {}", q.lines().next().unwrap_or_default());
                answered = step;
            }
            PasteStep::Done(info) => {
                println!("done {info:?}");
                break;
            }
        }
    }
}
