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
        "views" => {
            use cd_core::setup_appts::views::{Area, Source};
            let mut v = s.views_setup_open().unwrap();
            let print_views = |v: &cd_core::setup_appts::views::ViewsSetup| println!("VIEWS {}", v.rows().join(" | "));
            for a in &args[1..] {
                let f: Vec<&str> = a.split('|').collect();
                match f[0] {
                    "list" => print_views(&v),
                    "inc" => v.increment = f[1].parse().unwrap(),
                    "up" | "down" => {
                        s.views_move(&mut v, Some(f[1].parse().unwrap()), f[0] == "up").unwrap();
                        print_views(&v);
                    }
                    "close" => s.views_setup_close(&v).unwrap(),
                    "del" => {
                        let e = s.view_open(&v, f[1].parse().unwrap()).unwrap();
                        s.view_delete(&mut v, &e).unwrap();
                        print_views(&v);
                    }
                    "cancelnew" => {
                        let e = s.view_add(&v).unwrap();
                        s.view_delete(&mut v, &e).unwrap();
                        print_views(&v);
                    }
                    _ => {
                        let is_new = f[0] == "add";
                        let mut e = if is_new { s.view_add(&v).unwrap() } else { s.view_open(&v, f[1].parse().unwrap()).unwrap() };
                        {
                            let yn = |b: bool| if b { "Y" } else { "N" };
                            let sel = |v: &[bool]| v.iter().enumerate().filter(|x| *x.1).map(|x| x.0.to_string()).collect::<Vec<_>>().join(",");
                            println!(
                                "FIELDS {}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                                e.description, e.rows_per_incr, e.width_op_minimum, e.scroll_time, yn(e.dynamic_scroll), yn(e.bubbles_disabled), yn(e.only_sched_provs), yn(e.only_sched_prov_days),
                                e.before_time, e.after_time, sel(&e.ops_sel), sel(&e.provs_sel), e.waiting_rm, e.stack_ur, e.stack_lr
                            );
                            let names = |v: &[(i64, String)]| v.iter().map(|x| x.1.clone()).collect::<Vec<_>>().join(",");
                            println!("LISTS {} / {}", names(&e.ops), names(&e.provs));
                        }
                        let spec = f.get(if is_new { 1 } else { 2 }).copied().unwrap_or("");
                        let area = |x: &str| match x {
                            "M" => Area::Main,
                            "U" => Area::Ur,
                            _ => Area::Lr,
                        };
                        let idx = |t: &str| t.split(',').filter(|x| !x.is_empty()).map(|x| x.parse::<usize>().unwrap()).collect::<Vec<_>>();
                        for (k, val) in kv(spec) {
                            match k.as_str() {
                                "desc" => e.description = val,
                                "rows" => e.rows_per_incr = val,
                                "width" => e.width_op_minimum = val,
                                "scroll" => e.scroll_time = val,
                                "dyn" => e.dynamic_scroll = val == "Y",
                                "bub" => e.bubbles_disabled = val == "Y",
                                "osp" => e.only_sched_provs = val == "Y",
                                "ospd" => e.only_sched_prov_days = val == "Y",
                                "before" => e.before_time = val,
                                "after" => e.after_time = val,
                                "ops" => {
                                    let i = idx(&val);
                                    e.ops_sel = (0..e.ops.len()).map(|x| i.contains(&x)).collect();
                                }
                                "provs" => {
                                    let i = idx(&val);
                                    e.provs_sel = (0..e.provs.len()).map(|x| i.contains(&x)).collect();
                                }
                                "wr" => e.waiting_rm = val.parse().unwrap(),
                                "sur" => e.stack_ur = val.parse().unwrap(),
                                "slr" => e.stack_lr = val.parse().unwrap(),
                                "addel" | "addaf" | "addpf" => {
                                    let (i, sel) = match val.split_once('@') {
                                        Some((a, b)) => (a.parse::<usize>().unwrap(), Some(b.parse::<usize>().unwrap())),
                                        None => (val.parse().unwrap(), None),
                                    };
                                    let (el, af, pf) = e.available();
                                    let src = match k.as_str() {
                                        "addel" => Source::Element(el[i].0),
                                        "addaf" => Source::ApptField(af[i].0),
                                        _ => Source::PatField(pf[i].0),
                                    };
                                    e.add(src, sel);
                                }
                                "rem" | "up" | "down" => {
                                    let (a, r) = val.split_once(':').unwrap();
                                    let r: usize = r.parse().unwrap();
                                    if k == "rem" {
                                        e.remove(area(a), r);
                                    } else {
                                        e.move_row(area(a), r, k == "up");
                                    }
                                }
                                "item" => {
                                    let p: Vec<&str> = val.split(':').collect();
                                    let color = p.get(3).map(|c| c.parse::<i32>().unwrap());
                                    if let Some(m) = e.edit_item(area(p[0]), p[1].parse().unwrap(), color, p[2].parse().unwrap()) {
                                        println!("MSG {m}");
                                    }
                                }
                                x => panic!("{x}"),
                            }
                        }
                        for (name, a) in [("Main", Area::Main), ("UR", Area::Ur), ("LR", Area::Lr)] {
                            let cells: Vec<String> = e.rows(a).into_iter().map(|(t, c, bg)| format!("{t}#{}{c}", if bg { "b" } else { "t" })).collect();
                            println!("grid{name}: {}", cells.join(" | "));
                        }
                        let (el, af, pf) = e.available();
                        for (name, l) in [("gridAvailable", el), ("gridApptFieldDefs", af), ("gridPatFieldDefs", pf)] {
                            println!("{name}: {}", l.into_iter().map(|x| x.1).collect::<Vec<_>>().join(" | "));
                        }
                        match s.view_save(&mut v, &mut e) {
                            Ok(()) => println!("SAVED OK"),
                            Err(err) => {
                                println!("MSG {err}");
                                println!("SAVED None");
                            }
                        }
                        print_views(&v);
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
