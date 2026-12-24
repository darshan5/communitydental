//! Display Fields and Required Fields on cdtest, as the reference program SetupDispRef: `cats`, `lists`,
//! `df <cat> step...` (grid, add|i,j, rem|i,j, up|i,j, down|i,j, default, edit|row|desc|over|width, save, close) and
//! `rf step...` (grid, type|n, add|i,j, rem|i,j, sel|i,j, cdel|rows, med|0/1, close, and for the condition window
//! cnew, cedit|row, ctype|i, cvals|i,j, crel|i, cop1|i, cop2|i, ct1|text, ct2|text, cshow, csave, cdelete).
use cd_core::setup_display::{available_list, default_list, required::CondEdit};
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::{DisplayField, DisplayFieldCategory};

fn ints(s: Option<&&str>) -> Vec<usize> {
    s.map_or(vec![], |s| s.split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect())
}

fn show(d: &DisplayField) -> String {
    format!("{}|{}|{}|{}", d.internal_name, d.description, d.description_override, d.column_width)
}

fn tf(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "cats" => {
            for (c, t) in s.display_field_categories().unwrap() {
                println!("{} {}", c.0, t);
            }
        }
        "lists" => {
            let ctx = s.display_fields_ctx().unwrap();
            for c in 0..=21 {
                if c == 8 {
                    continue;
                }
                let cat = DisplayFieldCategory(c);
                println!("DEFAULT {c}");
                for d in default_list(cat, &ctx) {
                    println!("  {}|{}", show(&d), d.item_order);
                }
                println!("AVAIL {c}");
                for d in available_list(cat, &ctx) {
                    println!("  {}|{}", show(&d), d.item_order);
                }
            }
        }
        "df" => df(&mut s, &args[1..]),
        "rf" => rf(&mut s, &args[1..]),
        _ => {}
    }
}

fn df(s: &mut Session, args: &[String]) {
    let mut w = s.display_fields_open(DisplayFieldCategory(args[0].parse().unwrap())).unwrap();
    let mut sel: Vec<usize> = vec![];
    for a in &args[1..] {
        let f: Vec<&str> = a.split('|').collect();
        let msg = |r: cd_core::Result<()>| {
            if let Err(e) = r {
                println!("MSG {}", e.0);
            }
        };
        match f[0] {
            "grid" => {
                println!("LABEL {} changed={}", w.label(), tf(w.changed));
                for r in w.rows() {
                    println!("  {}", r.join(" | "));
                }
                println!("SEL {}", sel.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","));
                println!("AVAIL");
                for t in w.available_texts() {
                    println!("  {t}");
                }
            }
            "add" => {
                msg(w.add(&ints(f.get(1))));
                sel.clear();
            }
            "rem" => {
                msg(w.remove(&ints(f.get(1))));
                sel.clear();
            }
            "up" | "down" => {
                let ix = ints(f.get(1));
                let r = if f[0] == "up" { w.up(&ix) } else { w.down(&ix) };
                match r {
                    Ok(n) => sel = n,
                    Err(e) => println!("MSG {}", e.0),
                }
            }
            "default" => {
                w.set_default();
                sel.clear();
            }
            "edit" => {
                msg(w.edit(f[1].parse().unwrap(), f[2], f[3], f[4]));
                sel.clear();
            }
            "save" => match s.display_fields_save(&mut w) {
                Ok(()) => println!("SAVED"),
                Err(e) => println!("MSG {}", e.0),
            },
            "close" => s.display_fields_close().unwrap(),
            _ => {}
        }
    }
}

fn rf(s: &mut Session, args: &[String]) {
    let mut w = s.required_fields_open().unwrap();
    let mut ce: Option<CondEdit> = None;
    for a in args {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "grid" => {
                println!("TYPE {}", w.field_type);
                for r in w.rows() {
                    println!("  {}", r.join(" | "));
                }
                println!("AVAIL {}", w.available.join(","));
                println!("EXPL {}", w.explanation);
                println!("MED {} {}", tf(w.medicaid_length), tf(w.medicaid_visible));
                println!("CONDS");
                for r in w.condition_rows() {
                    println!("  {}", r.cells.join(" | ").replace("\r\n", "/"));
                }
            }
            "type" => Session::required_fields_type(&mut w, f[1].parse().unwrap()),
            "add" => s.required_fields_add(&mut w, &ints(f.get(1))).unwrap(),
            "sel" => w.select(&ints(f.get(1))),
            "rem" => {
                let ix = ints(f.get(1));
                let asks = Session::required_fields_remove_asks(&w, &ix);
                s.required_fields_remove(&mut w, &ix).unwrap();
                if asks {
                    println!("ASKED");
                }
            }
            "cdel" => {
                if let Err(e) = s.required_conditions_delete(&mut w, &ints(f.get(1))) {
                    println!("MSG {}", e.0);
                }
            }
            "med" => w.medicaid_length = f[1] == "1",
            "cnew" => ce = Some(s.required_condition_open(&w, None).unwrap()),
            "cedit" => ce = Some(s.required_condition_open(&w, Some(f[1].parse().unwrap())).unwrap()),
            "ctype" => ce.as_mut().unwrap().choose_type(f[1].parse().unwrap()),
            "cvals" => {
                let mut v = ints(f.get(1));
                v.sort();
                ce.as_mut().unwrap().value_sel = v;
            }
            "crel" => ce.as_mut().unwrap().relationship = Some(f[1].parse().unwrap()),
            "cop1" => ce.as_mut().unwrap().op1 = Some(f[1].parse().unwrap()),
            "cop2" => ce.as_mut().unwrap().op2 = Some(f[1].parse().unwrap()),
            "ct1" => ce.as_mut().unwrap().text1 = f.get(1).unwrap_or(&"").to_string(),
            "ct2" => ce.as_mut().unwrap().text2 = f.get(1).unwrap_or(&"").to_string(),
            "cshow" => {
                let e = ce.as_ref().unwrap();
                let opt = |o: Option<usize>| o.map_or(-1, |i| i as i64);
                println!("CTYPES {} sel={}", e.types.iter().map(|t| t.1.clone()).collect::<Vec<_>>().join(","), opt(e.type_sel));
                println!("CVALS {} sel={}", e.values.join(","), e.value_sel.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","));
                let rel = if e.type_sel.is_some() { e.relationship_items().join(",") } else { String::new() };
                println!("CREL {} sel={}", rel, opt(e.relationship));
                println!("COPS {} {} T1={} T2={}", opt(e.op1), opt(e.op2), e.text1, e.text2);
            }
            "csave" | "cdelete" => {
                let e = ce.as_mut().unwrap();
                let r = if f[0] == "csave" { s.required_condition_save(e).map(|_| true) } else { s.required_condition_delete(e) };
                match r {
                    Ok(true) => {
                        println!("CRESULT OK");
                        s.required_fields_refresh(&mut w).unwrap();
                        let sel = w.selected.into_iter().collect::<Vec<_>>();
                        w.select(&sel);
                    }
                    Ok(false) => println!("CRESULT Cancel"),
                    Err(e) => println!("MSG {}", e.0),
                }
            }
            "close" => s.required_fields_close(&w).unwrap(),
            _ => {}
        }
    }
}
