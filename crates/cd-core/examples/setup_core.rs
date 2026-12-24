//! Setup windows on cdtest, as the reference program SetupCoreRef: rows|cat, defedit|defNum or new:cat|fields,
//! hide|defNum, swap|a|b, alpha|cat, close. Fields: name=, value=, hidden=Y/N, color=argb, nocolor=Y/N.
use cd_core::setup_core::defs::cat_options;
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::{Def, DefCat};

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "rows" => {
                let c: i64 = f[1].parse().unwrap();
                println!("ROWS {c}");
                for r in s.defs_rows(&cat_options(DefCat(c))).unwrap() {
                    println!("{}", r.cells.join(" | "));
                }
            }
            "defedit" => {
                let (d, is_new) = if let Some(c) = f[1].strip_prefix("new:") {
                    (s.def_new(DefCat(c.parse().unwrap())).unwrap(), true)
                } else {
                    (s.session_def(f[1].parse().unwrap()), false)
                };
                let o = cat_options(d.category);
                let mut e = s.def_edit_open(d, &o, is_new).unwrap();
                for kv in f.get(2).copied().unwrap_or("").split(';').filter(|x| !x.is_empty()) {
                    let (k, v) = kv.split_once('=').unwrap();
                    match k {
                        "name" => e.name = v.into(),
                        "value" => e.value = v.into(),
                        "hidden" => e.hidden = v == "Y",
                        "nocolor" => {
                            e.no_color = v == "Y";
                        }
                        "color" => {
                            e.color = v.parse().unwrap();
                            e.no_color = e.color == 0;
                        }
                        x => panic!("{x}"),
                    }
                }
                if f.get(3) == Some(&"delete") {
                    match s.def_delete(&e) {
                        Ok(()) => println!("DELETED True"),
                        Err(err) => println!("DELETED False {err}"),
                    }
                    continue;
                }
                match s.def_edit_save(&mut e, true) {
                    Ok(_) => println!("SAVED OK"),
                    Err(err) => println!("SAVED None {err}"),
                }
            }
            "hide" => {
                let d = s.session_def(f[1].parse().unwrap());
                s.def_hide(&d).unwrap();
            }
            "swap" => {
                let (a, b) = (s.session_def(f[1].parse().unwrap()), s.session_def(f[2].parse().unwrap()));
                s.def_swap(&a, &b).unwrap();
            }
            "alpha" => s.defs_alphabetize(DefCat(f[1].parse().unwrap())).unwrap(),
            "close" => s.defs_close(true).unwrap(),
            x => panic!("{x}"),
        }
    }
}

trait DefLookup {
    fn session_def(&mut self, n: i64) -> Def;
}
impl DefLookup for cd_core::Session {
    fn session_def(&mut self, n: i64) -> Def {
        self.db.select_one::<Def>(n).unwrap().unwrap()
    }
}
