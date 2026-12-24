//! Setup > Appointments on cdtest, as the reference program SetupApptsRef: ops|types|recall then steps (see there).
use cd_core::{auth, open, Session};
use cd_db::Settings;
use std::collections::HashMap;

fn kv(spec: &str) -> Vec<(String, String)> {
    spec.split(';').filter(|x| !x.is_empty()).map(|x| {
        let (k, v) = x.split_once('=').unwrap();
        (k.to_string(), v.to_string())
    }).collect()
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "ops" => {
            let mut v = s.ops_setup_open().unwrap();
            for a in &args[1..] {
                let f: Vec<&str> = a.split('|').collect();
                match f[0] {
                    "up" | "down" => {
                        v.move_row(f[1].parse().unwrap(), f[0] == "up").unwrap();
                    }
                    "grid" => {
                        println!("GRID");
                        for r in v.rows() {
                            println!("{}", r.join(" | "));
                        }
                    }
                    "close" => s.ops_setup_close(&mut v).unwrap(),
                    _ => {
                        let (idx, sel) = if f[0] == "add" { (None, f[1].parse::<i64>().ok().filter(|x| *x >= 0).map(|x| x as usize)) } else { (Some(f[1].parse().unwrap()), None) };
                        let mut e = s.op_edit_open(&v, idx, sel).unwrap();
                        for (k, val) in kv(f[2]) {
                            let o = &mut e.row.op;
                            match k.as_str() {
                                "name" => o.op_name = val,
                                "abbrev" => o.abbrev = val,
                                "hidden" => o.is_hidden = val == "Y",
                                "hygiene" => o.is_hygiene = val == "Y",
                                "prosp" => o.set_prospective = val == "Y",
                                "ws" => o.is_web_sched = val == "Y",
                                "prov" => o.prov_dentist = val.parse().unwrap(),
                                "hyg" => o.prov_hygienist = val.parse().unwrap(),
                                "type" => o.operatory_type = val.parse().unwrap(),
                                x => panic!("{x}"),
                            }
                        }
                        match s.op_edit_save(&mut v, &mut e) {
                            Ok(()) => println!("SAVED OK"),
                            Err(err) => println!("SAVED None {err}"),
                        }
                    }
                }
            }
        }
        "types" => {
            let mut v = s.appt_types_open().unwrap();
            for a in &args[1..] {
                let f: Vec<&str> = a.split('|').collect();
                match f[0] {
                    "up" | "down" => {
                        v.move_row(Some(f[1].parse().unwrap()), f[0] == "up").unwrap();
                    }
                    "grid" => {
                        println!("GRID");
                        for (r, _) in v.rows() {
                            println!("{}", r.join(" | "));
                        }
                    }
                    "prompt" => {
                        v.prompt = f[1] == "Y";
                        v.changed = true;
                    }
                    "warn" => {
                        v.warn = f[1] == "Y";
                        v.changed = true;
                    }
                    "close" => s.appt_types_close(&mut v).unwrap(),
                    "del" => {
                        let e = s.appt_type_open(&v, Some(f[1].parse().unwrap())).unwrap();
                        match s.appt_type_delete_check(&e) {
                            Ok(()) => Session::appt_type_remove(&mut v, &e),
                            Err(err) => println!("MSG {err}"),
                        }
                    }
                    _ => {
                        let idx = if f[0] == "add" { None } else { Some(f[1].parse().unwrap()) };
                        let mut e = s.appt_type_open(&v, idx).unwrap();
                        for (k, val) in kv(f[if f[0] == "add" { 1 } else { 2 }]) {
                            match k.as_str() {
                                "name" => e.t.appointment_type_name = val,
                                "color" => e.color = val.parse().unwrap(),
                                "hidden" => e.t.is_hidden = val == "Y",
                                "time" => e.time = val,
                                "codes" => s.appt_type_add_codes(&mut e, &val, false).unwrap(),
                                "req" => s.appt_type_add_codes(&mut e, &val, true).unwrap(),
                                "needed" => e.needed = val.parse().unwrap(),
                                "blk" => {
                                    let nums: Vec<i64> = val.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
                                    for b in &mut e.blockouts {
                                        b.1 = nums.contains(&b.0.def_num);
                                    }
                                }
                                x => panic!("{x}"),
                            }
                        }
                        s.appt_type_save(&mut v, &mut e, false).unwrap();
                        println!("SAVED OK");
                    }
                }
            }
        }
        "recall" => {
            for a in &args[1..] {
                let f: Vec<&str> = a.split('|').collect();
                match f[0] {
                    "grid" => {
                        let v = s.recall_types_open().unwrap();
                        println!("GRID");
                        for r in v.rows {
                            println!("{}", r.join(" | "));
                        }
                    }
                    "delrec" => {
                        let mut e = s.recall_type_open(Some(f[1].parse().unwrap())).unwrap();
                        s.recall_type_delete_recalls(&mut e).unwrap();
                    }
                    _ => {
                        let num = if f[0] == "add" { None } else { Some(f[1].parse().unwrap()) };
                        let mut e = s.recall_type_open(num).unwrap();
                        let mut blk: Option<Vec<i64>> = None;
                        let fields: HashMap<String, String> = kv(f[if f[0] == "add" { 1 } else { 2 }]).into_iter().collect();
                        for (k, val) in kv(f[if f[0] == "add" { 1 } else { 2 }]) {
                            match k.as_str() {
                                "desc" => e.t.description = val,
                                "special" => e.special = val.parse().unwrap(),
                                "trig" => {
                                    for c in val.split(',') {
                                        s.recall_type_add_code(&mut e, c, true).unwrap();
                                    }
                                }
                                "notrig" => e.triggers.clear(),
                                "years" => e.years = val,
                                "months" => e.months = val,
                                "weeks" => e.weeks = val,
                                "days" => e.days = val,
                                "pat" => e.t.time_pattern = val,
                                "procs" => e.t.procedures = val,
                                "append" => e.t.append_to_special = val == "Y",
                                "age" => e.age_adult = val,
                                "blk" => blk = Some(val.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect()),
                                x => panic!("{x}"),
                            }
                        }
                        let _ = fields;
                        if let Some(nums) = blk {
                            let all = s.recall_type_blockout_choices().unwrap();
                            e.blockouts = all.into_iter().filter(|d| nums.contains(&d.def_num)).collect();
                        }
                        s.recall_type_save(&mut e).unwrap();
                        s.recall_type_save_blockouts(&e).unwrap();
                        println!("SAVED OK");
                    }
                }
            }
        }
        x => panic!("{x}"),
    }
}
