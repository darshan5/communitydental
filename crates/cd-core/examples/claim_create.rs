//! The Account's Insurance button on cdtest (to compare with the reference program): claim_create claimcreate pat[:procs]...
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let medical = std::env::args().nth(1).as_deref() == Some("claimmed");
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split(':').collect();
        let procs: Vec<i64> = f.get(1).map_or(vec![], |x| x.split(',').map(|n| n.parse().unwrap()).collect());
        if medical {
            match s.claims_create_medical(f[0].parse().unwrap(), &procs, &[]) {
                Ok(cd_core::claims::ClaimsCreated::Made { made, .. }) => println!("created {made:?}"),
                Ok(cd_core::claims::ClaimsCreated::Failed { error, .. }) => println!("refused {a}: {error}"),
                Ok(cd_core::claims::ClaimsCreated::Ask { question, .. }) => println!("asked {a}: {question}"),
                Err(e) => println!("refused {a}: {}", e.0),
            }
            continue;
        }
        match s.claims_create(f[0].parse().unwrap(), &procs, false).map(|r| r.0) {
            Ok(c) => println!("created {c:?}"),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
