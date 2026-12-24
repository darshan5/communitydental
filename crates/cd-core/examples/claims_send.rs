//! Send Claims on cdtest, as the reference program's claimsend mode. Steps: "grid" prints the queue grid,
//! "filter|carrier|prov|proc|customIndex" sets the filters, "hist|from|to|typeIdx,.." prints the history grid,
//! "undo|rowIdx,.." undoes history rows (after Yes), "refresh" reads the queue again.
use cd_core::claims_send::SendView;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    s.today_override = std::env::var("CD_TODAY").ok().and_then(|d| chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok());
    let mut v: SendView = s.claims_send_open().unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "grid" => {
                println!("GRID");
                for (_, cells) in v.rows() {
                    println!("{}", cells.join(" | "));
                }
            }
            "filter" => {
                v.carrier_filter = f[1].into();
                v.prov_filter = f[2].into();
                v.proc_filter = f[3].into();
                v.custom_index = f[4].parse().unwrap();
            }
            "hist" => {
                v.hist_from = f[1].into();
                v.hist_to = f[2].into();
                let chosen: Vec<usize> = if f[3].is_empty() { (0..v.hist_types.len()).collect() } else { f[3].split(',').map(|x| x.parse().unwrap()).collect() };
                v.hist_chosen = (0..v.hist_types.len()).map(|i| chosen.contains(&i)).collect();
                s.claims_send_history(&mut v).unwrap();
                println!("HIST");
                for r in &v.history {
                    println!("{}", r.cells.join(" | "));
                }
            }
            "undo" => {
                let rows: Vec<usize> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
                match s.claims_send_undo_check(&v, &rows) {
                    Err(e) => println!("MSG {e}"),
                    Ok(()) => s.claims_send_undo(&mut v, &rows).unwrap(),
                }
            }
            "refresh" => s.claims_send_refresh(&mut v).unwrap(),
            "validate" => {
                let nums: Vec<i64> = f[1].split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                for m in s.claims_send_validate(&mut v, &nums).unwrap() {
                    println!("MSG {m}");
                }
            }
            "send" => {
                let mut sel: Vec<i64> = f[2].split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                let answers = cd_core::claims_send::SendAnswers::default();
                match s.claims_send_eclaims(&mut v, &mut sel, f[1].parse().unwrap(), &answers) {
                    Ok(cd_core::claims_send::SendOutcome::Ask(a)) => println!("ASK {a:?}"),
                    Ok(cd_core::claims_send::SendOutcome::Done { messages, .. }) => {
                        for m in messages {
                            println!("MSG {m}");
                        }
                    }
                    Err(e) => println!("ERR {e}"),
                }
            }
            x => panic!("{x}"),
        }
    }
}
