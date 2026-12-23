//! The progress notes' Delete on cdtest (to compare with the reference program): chart_delete chartdelete pat:procs...
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let (p, list) = a.split_once(':').unwrap();
        let procs: Vec<i64> = list.split(',').map(|x| x.parse().unwrap()).collect();
        match s.chart_delete_procs(p.parse().unwrap(), &procs) {
            Ok(m) => println!("done {m:?}"),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
