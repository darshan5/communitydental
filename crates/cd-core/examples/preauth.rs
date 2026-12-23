//! Preauthorizations on cdtest (to compare with the reference program):
//! preauth preauth "pat:proc,proc[:insSubNum:relat]"... or "C<claimNum>|est,..|remark,.." to receive one.
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::{Relat, TreatPlanStatus};

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let parts: Vec<&str> = a.split('|').collect();
        if let Some(n) = parts[0].strip_prefix('C') {
            let mut v = s.claim_open(n.parse().unwrap(), false).unwrap();
            let mut lines = match s.claim_pay_by_proc(&v, &[]) {
                Ok(l) => l,
                Err(e) => {
                    println!("refused {a}: {}", e.0);
                    continue;
                }
            };
            let ests: Vec<&str> = parts.get(1).map(|x| x.split(',').collect()).unwrap_or_default();
            let rems: Vec<&str> = parts.get(2).map(|x| x.split(',').collect()).unwrap_or_default();
            for (i, l) in lines.iter_mut().enumerate() {
                if let Some(e) = ests.get(i) {
                    l.ins_pay = e.to_string();
                }
                if let Some(r) = rems.get(i) {
                    l.remarks = r.to_string();
                }
            }
            s.claim_pay_preauth_save(&mut v, &mut lines).unwrap();
            let mut f = s.claim_fields(&v);
            f.status = "R".into();
            if f.date_received.is_empty() {
                f.date_received = cd_core::format::short_date(s.today());
            }
            match s.claim_save_as(&mut v, &f, &[], true) {
                Ok(r) => {
                    let _ = s.claim_received_followup(&v, false);
                    println!("received {a}: {r:?}");
                }
                Err(e) => println!("refused save {a}: {}", e.0),
            }
            continue;
        }
        let f: Vec<&str> = parts[0].split(':').collect();
        let procs: Vec<i64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
        let choice = if f.len() > 2 { Some((f[2].parse().unwrap(), Relat(f[3].parse().unwrap()))) } else { None };
        match s.preauth_create(f[0].parse().unwrap(), TreatPlanStatus::Active, &procs, choice) {
            Ok(Some(n)) => println!("preauth {a}: {n}"),
            Ok(None) => println!("asks plan {a}"),
            Err(e) => println!("refused {a}: {}", e.0),
        }
    }
}
