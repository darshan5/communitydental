//! The Edit Claim window on cdtest (to compare with the reference program):
//! claim_edit claimedit "claimNum|key=val;...|save|delete|cancel|answers|isNew"...
use cd_core::claims::ClaimSave;
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        let is_new = f.get(4) == Some(&"1");
        let mut v = match s.claim_open(f[0].parse().unwrap(), is_new) {
            Ok(v) => v,
            Err(e) => {
                println!("refused {a}: {}", e.0);
                continue;
            }
        };
        let mut fl = s.claim_fields(&v);
        for kv in f[1].split(';').filter(|x| !x.is_empty()) {
            let (k, val) = kv.split_once('=').unwrap();
            match k {
                "status" => fl.status = val.into(),
                "datesent" => fl.date_sent = val.into(),
                "daterec" => fl.date_received = val.into(),
                "note" => fl.note = val.into(),
                "provtreat" => fl.prov_treat = val.parse().unwrap(),
                "place" => fl.place_service = val.parse().unwrap(),
                "medtype" => fl.med.med_type = val.parse().unwrap(),
                "billtype" => fl.med.uniform_bill_type = val.into(),
                "admtype" => fl.med.admission_type = val.into(),
                "admsrc" => fl.med.admission_source = val.into(),
                "patstat" => fl.med.patient_status = val.into(),
                "dateill" => fl.med.date_illness = val.into(),
                "dateillq" => fl.med.date_illness_qualifier = val.parse().unwrap(),
                "dateoth" => fl.med.date_other = val.into(),
                "dateothq" => fl.med.date_other_qualifier = val.parse().unwrap(),
                "outlab" => fl.med.is_outside_lab = val == "1",
                "cond" => {
                    let cc: Vec<&str> = val.split(',').collect();
                    for (k, c) in fl.med.cond.iter_mut().enumerate() {
                        *c = cc.get(k).unwrap_or(&"").to_string();
                    }
                }
                "vals" => {
                    let vv: Vec<&str> = val.split(',').collect();
                    for (k, v) in fl.med.vals.iter_mut().enumerate() {
                        let (a, b) = vv.get(k).map_or(("", ""), |x| x.split_once(':').unwrap_or((x, "")));
                        *v = (a.to_string(), b.to_string());
                    }
                }
                _ => panic!("{k}"),
            }
        }
        let answers: Vec<bool> = f.get(3).unwrap_or(&"").chars().map(|c| c == 'Y').collect();
        let r = match f[2] {
            "delete" => s.claim_delete(&mut v, &fl).map(|_| "deleted".to_string()),
            "cancel" => s.claim_cancel_new(&v).map(|_| "cancelled".to_string()),
            _ => {
                let mut answered = vec![];
                let mut i = 0;
                loop {
                    match s.claim_save(&mut v, &fl, &answered) {
                        Ok(ClaimSave::Done) => break Ok("saved".to_string()),
                        Ok(ClaimSave::Ask(q)) => {
                            let y = answers.get(i).copied().unwrap_or(false);
                            i += 1;
                            if !y {
                                break Ok("asked, no".to_string());
                            }
                            answered.push(q);
                        }
                        Err(e) => break Err(e),
                    }
                }
            }
        };
        println!("{a}: {:?}", r.map_err(|e| e.0));
    }
}
