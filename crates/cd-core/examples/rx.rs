//! Prescriptions on cdtest, as the reference program's rx mode: list|drug|disp|Y/N, new|pat|def(0 blank)|fields,
//! edit|rxnum|fields, del|rxnum. Fields: date=,drug=,sig=,disp=,refills=,notes=,instr=,ctrl=Y/N,status=i,prov=n.
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        if f[0] == "list" {
            let mut v = s.rx_select_open().unwrap();
            v.drug = f[1].into();
            v.disp = f[2].into();
            v.controlled_only = f[3] == "Y";
            println!("LIST");
            for (n, c) in v.rows() {
                println!("{n} | {}", c.join(" | "));
            }
            continue;
        }
        let mut e = match f[0] {
            "new" => s.rx_new(f[1].parse().unwrap(), Some(f[2].parse::<i64>().unwrap()).filter(|x| *x != 0)).unwrap(),
            _ => s.rx_open(f[1].parse().unwrap()).unwrap(),
        };
        println!("LOAD date={} prov={} provs={}", e.date, e.prov_num, e.provs.iter().map(|p| p.1.clone()).collect::<Vec<_>>().join(","));
        if f[0] == "del" {
            s.rx_delete(&e).unwrap();
            continue;
        }
        let spec = f.get(if f[0] == "new" { 3 } else { 2 }).copied().unwrap_or("");
        for kv in spec.split(';').filter(|x| !x.is_empty()) {
            let (k, v) = kv.split_once('=').unwrap();
            match k {
                "date" => e.date = v.into(),
                "drug" => e.rx.drug = v.into(),
                "sig" => e.rx.sig = v.into(),
                "disp" => e.rx.disp = v.into(),
                "refills" => e.rx.refills = v.into(),
                "notes" => e.rx.notes = v.into(),
                "instr" => e.rx.patient_instruction = v.into(),
                "ctrl" => e.rx.is_controlled = v == "Y",
                "status" => e.rx.send_status = cd_model::RxSendStatus(v.parse().unwrap()),
                "prov" => e.prov_num = v.parse().unwrap(),
                x => panic!("{x}"),
            }
        }
        match s.rx_save(&mut e, 0) {
            Ok(()) => println!("SAVED True"),
            Err(err) => println!("SAVED False {err}"),
        }
    }
}
