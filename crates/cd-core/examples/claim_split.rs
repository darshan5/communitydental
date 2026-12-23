//! Split Claim on cdtest (to compare with the reference program): claim_split claimsplit "claimNum|rowIdx,.."...
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let mut v = s.claim_open(f[0].parse().unwrap(), false).unwrap();
        let fl = s.claim_fields(&v);
        let rows: Vec<usize> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
        match s.claim_split(&mut v, &fl, &rows) {
            Ok(n) => println!("split {a}: {n}"),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
