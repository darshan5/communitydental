//! The 837 5010 writer and validator on cdtest, with the reference program's modes:
//!   gen <clearinghouseNum> <batch> <medType> <claimNums,...>
//!   val <clearinghouseNum> <claimNum> [ub]
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::*;
use std::io::Write;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let hq = s.db.select_one::<Clearinghouse>(a[1].parse().unwrap()).unwrap().unwrap();
    let ch = s.clearinghouse_override(&hq, 0).unwrap();
    let out = match a[0].as_str() {
        "gen" => {
            let claims: Vec<i64> = a[4].split(',').map(|x| x.parse().unwrap()).collect();
            match s.x837_generate(&ch, a[2].parse().unwrap(), &claims, EnumClaimMedType(a[3].parse().unwrap())) {
                Ok(t) => t,
                Err(e) => format!("ERROR {}\n", e.0),
            }
        }
        "val" => {
            let (m, w, e) = s.x837_validate(&ch, a[2].parse().unwrap(), a.get(3).map(|x| x == "ub").unwrap_or(false)).unwrap();
            format!("MissingData: {m}\nWarnings: {w}\nErrorsPreventingSave: {e}\n")
        }
        _ => panic!("usage"),
    };
    std::io::stdout().write_all(out.as_bytes()).unwrap();
}
