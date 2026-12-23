//! The progress notes' Set Complete, Set EC and Set EO on cdtest (to compare with the reference program):
//! chart_status chartstatus pat:status:procs:date:answers...
use cd_core::proc_edit::StatusAsk;
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::ProcStat;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split(':').collect();
        let status = match f[1] {
            "C" => ProcStat::C,
            "EC" => ProcStat::EC,
            "EO" => ProcStat::EO,
            _ => ProcStat::TP,
        };
        let procs: Vec<i64> = f[2].split(',').map(|x| x.parse().unwrap()).collect();
        let date = if f[3] == "-" { "" } else { f[3] };
        let answers: Vec<bool> = f.get(4).unwrap_or(&"").chars().map(|c| c == 'Y').collect();
        let mut answered = vec![];
        let mut i = 0;
        loop {
            match s.chart_set_status(f[0].parse().unwrap(), &procs, status, date, &answered) {
                Ok(None) => {
                    println!("set {a}");
                    break;
                }
                Ok(Some(StatusAsk::AdjustmentsGo(n))) => {
                    let y = answers.get(i).copied().unwrap_or(false);
                    i += 1;
                    if !y {
                        println!("asked, no");
                        break;
                    }
                    answered.push(n);
                }
                Err(e) => {
                    println!("refused {a}: {}", e.0);
                    break;
                }
            }
        }
    }
}
