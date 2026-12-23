//! Batch Insurance on cdtest (to compare with the reference program):
//! batch_ins batchins "carrier|checkNum|amount|claim,claim|save or close|detach claim or -"...
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let mut c = s.check_new().unwrap();
        let mut fl = s.check_fields(&c);
        fl.carrier = f[0].into();
        fl.check_num = f[1].into();
        fl.amount = f[2].into();
        if let Err(e) = s.check_save(&mut c, &fl, false) {
            println!("refused check {a}: {}", e.0);
            continue;
        }
        let cp = c.payment.clone();
        let attached = s.batch_attached(cp.claim_payment_num).unwrap();
        let claims: Vec<i64> = f[3].split(',').map(|x| x.parse().unwrap()).collect();
        if s.batch_attach(&cp, &claims, attached.len()).unwrap() {
            println!("none some");
        }
        s.batch_attached(cp.claim_payment_num).unwrap();
        if f.len() > 5 && f[5] != "-" {
            s.batch_detach(&cp, &[f[5].parse().unwrap()]).unwrap();
            s.batch_attached(cp.claim_payment_num).unwrap();
        }
        match s.batch_close(cp.claim_payment_num, f[4] == "save", true) {
            Ok(_) => println!("batch {a}: {}", cp.claim_payment_num),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
