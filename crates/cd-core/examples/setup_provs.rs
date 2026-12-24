//! Employees and Practice on cdtest, as the reference program SetupProvsRef: empgrid|search|hid|furlo|nonfurlo|home|office,
//! empsave|num(0 new)|f=v;..., empdel|num, practice|f=v;...
use cd_core::setup_provs::{phone_reformat, PracticeEdit};
use cd_core::{auth, open};
use cd_db::Settings;
use std::collections::HashMap;

fn fields(spec: &str) -> Vec<(String, String)> {
    spec.split(';').filter(|x| !x.is_empty()).map(|kv| {
        let (k, v) = kv.split_once('=').unwrap();
        (k.to_string(), v.to_string())
    }).collect()
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "empgrid" => {
                let mut v = s.employees_open().unwrap();
                v.search = f[1].into();
                let y = |i: usize| f[i] == "Y";
                (v.show_hidden, v.show_furloughed, v.show_non_furloughed, v.show_home, v.show_office) = (y(2), y(3), y(4), y(5), y(6));
                println!("EMPGRID");
                for (_, c) in v.rows() {
                    println!("{}", c.join(" | "));
                }
            }
            "empsave" => {
                let mut v = s.employees_open().unwrap();
                let num: i64 = f[1].parse().unwrap();
                let mut e = s.employee_edit_open(&v, (num != 0).then_some(num)).unwrap();
                for (k, val) in fields(f.get(2).copied().unwrap_or("")) {
                    let em = &mut e.emp;
                    match k.as_str() {
                        "lname" => em.l_name = val,
                        "fname" => em.f_name = val,
                        "mi" => em.middle_i = val,
                        "payroll" => em.payroll_id = val,
                        "ext" => e.phone_ext = val,
                        "wireless" => em.wireless_phone = val,
                        "ework" => em.email_work = val,
                        "epers" => em.email_personal = val,
                        "hid" => em.is_hidden = val == "Y",
                        "furlo" => em.is_furloughed = val == "Y",
                        "home" => em.is_working_home = val == "Y",
                        "reports" => em.reports_to = val.parse().unwrap(),
                        x => panic!("{x}"),
                    }
                }
                match s.employee_save(&mut v, &mut e) {
                    Ok(()) => println!("SAVED OK"),
                    Err(err) => println!("MSG {err}"),
                }
            }
            "empdel" => match s.employee_delete(f[1].parse().unwrap()) {
                Ok(()) => println!("DELETED"),
                Err(err) => println!("MSG {err}"),
            },
            "practice" => {
                let mut p: PracticeEdit = s.practice_open().unwrap();
                println!(
                    "LOAD {}",
                    [
                        p.title.clone(),
                        p.address.clone(),
                        p.city.clone(),
                        p.phone.clone(),
                        p.fax.clone(),
                        p.bill_phone.clone(),
                        p.pay_phone.clone(),
                        p.default_prov.unwrap_or(0).to_string(),
                        p.bill_type.map_or(-1, |i| i as i64).to_string(),
                        p.place_service.to_string(),
                        match p.ins_billing { 0 => "0".into(), -1 => "-1".into(), _ => p.ins_billing_prov.unwrap_or(0).to_string() },
                    ]
                    .join(" | ")
                );
                let _ = phone_reformat;
                let map: HashMap<&str, fn(&mut PracticeEdit) -> &mut String> = HashMap::from([
                    ("title", (|p: &mut PracticeEdit| &mut p.title) as fn(&mut PracticeEdit) -> &mut String),
                    ("addr", |p| &mut p.address),
                    ("addr2", |p| &mut p.address2),
                    ("city", |p| &mut p.city),
                    ("st", |p| &mut p.st),
                    ("zip", |p| &mut p.zip),
                    ("phone", |p| &mut p.phone),
                    ("fax", |p| &mut p.fax),
                    ("baddr", |p| &mut p.bill_address),
                    ("baddr2", |p| &mut p.bill_address2),
                    ("bcity", |p| &mut p.bill_city),
                    ("bst", |p| &mut p.bill_st),
                    ("bzip", |p| &mut p.bill_zip),
                    ("bphone", |p| &mut p.bill_phone),
                    ("paddr", |p| &mut p.pay_address),
                    ("paddr2", |p| &mut p.pay_address2),
                    ("pcity", |p| &mut p.pay_city),
                    ("pst", |p| &mut p.pay_st),
                    ("pzip", |p| &mut p.pay_zip),
                    ("pphone", |p| &mut p.pay_phone),
                    ("bank", |p| &mut p.bank_number),
                ]);
                for (k, val) in fields(f.get(1).copied().unwrap_or("")) {
                    if let Some(g) = map.get(k.as_str()) {
                        *g(&mut p) = val;
                        continue;
                    }
                    match k.as_str() {
                        "med" => p.medical_only = val == "Y",
                        "billclaims" => p.use_billing_on_claims = val == "Y",
                        "prov" => p.default_prov = Some(val.parse().unwrap()),
                        "billtype" => p.bill_type = Some(val.parse().unwrap()),
                        "pos" => p.place_service = val.parse().unwrap(),
                        "insbill" => {
                            let v: i64 = val.parse().unwrap();
                            p.ins_billing = if v > 0 { 1 } else { v };
                            p.ins_billing_prov = (v > 0).then_some(v);
                        }
                        x => panic!("{x}"),
                    }
                }
                match s.practice_save(&mut p) {
                    Ok(()) => println!("SAVED OK"),
                    Err(err) => println!("MSG {err}"),
                }
            }
            x => panic!("{x}"),
        }
    }
}
