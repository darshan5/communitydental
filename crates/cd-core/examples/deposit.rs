//! Deposit slips on cdtest (to compare with the reference program):
//! deposit deposit "new|startDate|pats|ins|memo|batch" "edit|num|date|memo|batch" "del|num"
use cd_core::{auth, open};
use cd_db::Settings;

fn pick(spec: &str, n: usize) -> Vec<bool> {
    match spec {
        "all" => vec![true; n],
        "none" => vec![false; n],
        _ => {
            let idx: Vec<usize> = spec.split(',').map(|x| x.parse().unwrap()).collect();
            (0..n).map(|i| idx.contains(&i)).collect()
        }
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let r = match f[0] {
            "del" => s.deposit_open(f[1].parse().unwrap()).and_then(|(v, _)| s.deposit_delete(&v)).map(|_| "deleted".to_string()),
            "edit" => s.deposit_open(f[1].parse().unwrap()).and_then(|(mut v, mut fl)| {
                fl.date = f[2].into();
                fl.memo = f[3].into();
                fl.batch = f[4].into();
                s.deposit_save(&mut v, &fl, true).map(|_| "edited".to_string())
            }),
            _ => s.deposit_new().and_then(|(mut v, mut fl)| {
                let d = chrono::NaiveDate::parse_from_str(f[1], "%Y-%m-%d").unwrap();
                fl.date_start = d.format("%-m/%-d/%Y").to_string();
                s.deposit_refresh(&mut v, &mut fl)?;
                v.sel_pats = pick(f[2], v.pats.len());
                v.sel_ins = pick(f[3], v.ins.len());
                fl.memo = f[4].into();
                fl.batch = f[5].into();
                s.deposit_save(&mut v, &fl, true).map(|_| format!("deposit {} {} {} {:.2}", v.deposit.deposit_num, v.pats.len(), v.ins.len(), v.deposit.amount))
            }),
        };
        match r {
            Ok(t) => println!("{t}"),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
