//! Types procedure codes into the Chart module's Enter Treatment panel on cdtest (to compare with the reference
//! program): chart_code chartcode pat:code:status:teeth:surf... (teeth comma-separated, - for none).
use cd_core::chart_entry::EnterTx;
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::ProcStat;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split(':').collect();
        let status = match f[2] {
            "TP" => ProcStat::TP,
            "C" => ProcStat::C,
            "EC" => ProcStat::EC,
            "EO" => ProcStat::EO,
            "R" => ProcStat::R,
            "Cn" => ProcStat::Cn,
            x => panic!("status {x}"),
        };
        let teeth = if f[3] == "-" { vec![] } else { f[3].split(',').map(String::from).collect() };
        let tx = EnterTx { status, date: String::new(), priority: 0, dx: 0, prognosis: 0, teeth, surf: if f[4] == "-" { String::new() } else { f[4].into() } };
        match s.enter_typed_code(f[0].parse().unwrap(), f[1], &tx) {
            Ok(n) => println!("added {n:?}"),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
