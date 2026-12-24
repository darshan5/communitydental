//! Insurance setup windows on cdtest, as the reference program SetupInsRef: cats ; cat|num or new|desc|pct|hidden|eben ;
//! move|catnum|up/down ; span|spannum or new:catnum|from|to ; spandel|spannum ; codes ; fmove|idx|up/down ;
//! fcode|num or new|desc|eclaim|group|excl ; fdel|num ; fsub|codenum|desc.
use cd_core::{auth, open, Session};
use cd_db::Settings;
use cd_model::*;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "cats" => {
                let v = s.ins_cats_open().unwrap();
                println!("CATS");
                for r in &v.rows {
                    println!("{}", r.cells().join(" | "));
                }
            }
            "cat" => {
                let mut v = s.ins_cats_open().unwrap();
                let mut e = s.ins_cat_edit(&v, if f[1] == "new" { None } else { Some(f[1].parse().unwrap()) }).unwrap();
                e.description = f[2].into();
                e.percent = f[3].into();
                e.hidden = f[4] == "Y";
                e.ebenefit = f[5].parse().unwrap();
                match s.ins_cat_save(&mut v, &mut e) {
                    Ok(()) => println!("SAVED OK"),
                    Err(err) => println!("MSG {err}"),
                }
            }
            "move" => {
                let mut v = s.ins_cats_open().unwrap();
                s.ins_cat_move(&mut v, f[1].parse().unwrap(), f[2] == "up").unwrap();
            }
            "span" | "spandel" => {
                let mut v = s.ins_cats_open().unwrap();
                let span = if let Some(c) = f[1].strip_prefix("new:") {
                    CovSpan { cov_cat_num: c.parse().unwrap(), ..Default::default() }
                } else {
                    s.db.select_one::<CovSpan>(f[1].parse::<i64>().unwrap()).unwrap().unwrap()
                };
                if f[0] == "spandel" {
                    s.ins_span_delete(&mut v, &span).unwrap();
                    continue;
                }
                assert!(!Session::ins_span_needs_question(f[2], f[3]), "test steps use standard codes");
                match s.ins_span_save(&mut v, &span, f[2], f[3]) {
                    Ok(()) => println!("SAVED OK"),
                    Err(err) => println!("MSG {err}"),
                }
            }
            "codes" => {
                let v = s.filing_codes_open().unwrap();
                println!("CODES");
                for r in v.rows() {
                    println!("{}", r.join(" | "));
                }
            }
            "fmove" => {
                let mut v = s.filing_codes_open().unwrap();
                s.filing_move(&mut v, Some(f[1].parse().unwrap()), f[2] == "up").unwrap();
            }
            "fcode" | "fdel" | "fsub" => {
                let mut v = s.filing_codes_open().unwrap();
                let mut e = s.filing_edit_open(&v, if f[1] == "new" { None } else { Some(f[1].parse().unwrap()) }).unwrap();
                match f[0] {
                    "fdel" => {
                        if let Err(err) = s.filing_edit_delete(&mut v, &e) {
                            println!("MSG {err}");
                        }
                    }
                    "fsub" => {
                        let sub = InsFilingCodeSubtype::default();
                        s.filing_subtype_save(&mut e, &sub, f[2]).unwrap();
                    }
                    _ => {
                        e.descript = f[2].into();
                        e.eclaim = f[3].into();
                        e.group = f[4].parse().unwrap();
                        e.exclude_other = f[5] == "Y";
                        match s.filing_edit_save(&mut v, &mut e) {
                            Ok(()) => println!("SAVED OK"),
                            Err(err) => println!("MSG {err}"),
                        }
                    }
                }
            }
            x => panic!("{x}"),
        }
    }
}
