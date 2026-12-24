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
    let mut pv = cd_core::setup_provs::ProvList::default();
    let print = |v: &cd_core::setup_provs::ProvList| {
        println!("PROVGRID");
        for (n, c, red) in v.grid() {
            println!("{n} | {}{}", c.join(" | "), if red { " (red)" } else { "" });
        }
    };
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        if f[0] == "provgrid" {
            pv = s.providers_open().unwrap();
            (pv.show_hidden, pv.show_deleted, pv.show_counts, pv.search) = (f[1] == "Y", f[2] == "Y", f[3] == "Y", f[4].into());
            s.providers_refresh(&mut pv).unwrap();
            print(&pv);
            continue;
        }
        if f[0] == "provmove" {
            let shown: Vec<i64> = pv.grid().iter().map(|r| r.0).collect();
            s.providers_move(&mut pv, &shown, f[1].parse().unwrap(), f[2] == "U").unwrap();
            print(&pv);
            continue;
        }
        if f[0] == "provalpha" {
            s.providers_alphabetize(&mut pv).unwrap();
            print(&pv);
            continue;
        }
        if f[0] == "provdups" {
            println!("DUPS {}", s.providers_duplicates().unwrap());
            continue;
        }
        if f[0] == "identsave" {
            let mut e = s.prov_edit_open(&pv, Some(f[1].parse().unwrap()), None, &[]).unwrap();
            let n: i64 = f[2].parse().unwrap();
            let mut id = if n == 0 { cd_model::ProviderIdent::default() } else { e.idents.iter().find(|x| x.provider_ident_num == n).cloned().unwrap() };
            (id.payor_id, id.supp_id_type, id.id_number) = (f[3].into(), cd_model::ProviderSupplementalID(f[4].parse().unwrap()), f[5].into());
            s.prov_ident_save(&mut e, &mut id).unwrap();
            continue;
        }
        if f[0] == "identdel" {
            let mut e = cd_core::setup_provs::ProvEdit::default();
            s.prov_ident_delete(&mut e, f[1].parse().unwrap()).unwrap();
            continue;
        }
        if f[0] == "provsave" {
            let num: i64 = f[1].parse().unwrap();
            let shown: Vec<i64> = pv.grid().iter().map(|r| r.0).collect();
            let after: i64 = f[2].parse().unwrap();
            let after = if after >= 0 { shown.get(after as usize).copied() } else { None };
            let mut e = s.prov_edit_open(&pv, if num == 0 { None } else { Some(num) }, after, &shown).unwrap();
            for (k, v) in fields(f.get(3).copied().unwrap_or("")) {
                let y = v == "Y";
                match k.as_str() {
                    "abbr" => e.p.abbr = v,
                    "lname" => e.p.l_name = v,
                    "fname" => e.p.f_name = v,
                    "mi" => e.p.mi = v,
                    "suffix" => e.p.suffix = v,
                    "pref" => e.p.preferred_name = v,
                    "ssn" => e.p.ssn = v,
                    "tin" => e.p.using_tin = y,
                    "lic" => e.clinic0.state_license = v,
                    "dea" => e.clinic0.dea_num = v,
                    "npi" => e.p.national_prov_id = v,
                    "medicaid" => e.p.medicaid_id = v,
                    "custom" => e.p.custom_id = v,
                    "sched" => e.p.sched_note = v,
                    "tax" => e.p.taxonomy_code_override = v,
                    "birth" => e.birthdate = v,
                    "goal" => e.prod_goal = v,
                    "sec" => e.p.is_secondary = y,
                    "sig" => e.p.sig_on_file = y,
                    "hidrep" => e.p.is_hidden_report = y,
                    "notperson" => e.p.is_not_person = y,
                    "hid" => e.p.is_hidden = y,
                    "fee" => e.fee_index = v.parse().unwrap(),
                    "spec" => e.specialty_index = v.parse().unwrap(),
                    "billover" => e.p.prov_num_billing_override = v.parse().unwrap(),
                    "color" => {
                        e.p.prov_color = v.parse().unwrap();
                        e.transparent = false;
                    }
                    x => panic!("{x}"),
                }
            }
            let answers = cd_core::setup_provs::ProvAnswers { hide_ins_billing: true, duplicate_abbr: true, erx: true, future_schedule: true };
            match s.prov_edit_save(&mut pv, &mut e, &answers) {
                Ok(cd_core::setup_provs::ProvSave::Done(_)) => {
                    println!("SAVED OK");
                    print(&pv);
                }
                Ok(cd_core::setup_provs::ProvSave::Ask(q)) => println!("ASK {q:?}"),
                Err(err) => println!("MSG {err}"),
            }
            continue;
        }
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
