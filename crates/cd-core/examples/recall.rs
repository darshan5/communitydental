//! The patient's recalls on cdtest, as the reference program's recall mode: grid|pat, perio|pat, add|pat|fields,
//! edit|recallnum|fields, del|recallnum. Fields: type=i, asap=Y/N, dis=Y/N, bal=, disdate=, due=, y=,m=,w=,d=, pat=, status=i, note=.
use cd_core::{auth, open, Session};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        if f[0] == "grid" || f[0] == "perio" {
            let mut v = s.recalls_pat_open(f[1].parse().unwrap()).unwrap();
            if f[0] == "perio" {
                if let Err(e) = s.recalls_pat_toggle_perio(&mut v) {
                    println!("MSG {e}");
                }
            }
            println!("GRID");
            for r in &v.rows {
                let mut c = r.cells.clone();
                if r.overdue {
                    c[2] += "*";
                }
                println!("{}", c.join(" | "));
            }
            continue;
        }
        let mut e = match f[0] {
            "add" => s.recall_edit_open(f[1].parse().unwrap(), None).unwrap(),
            _ => s.recall_edit_open(0, Some(f[1].parse().unwrap())).unwrap(),
        };
        if f[0] == "del" {
            s.recall_delete(&e).unwrap();
            continue;
        }
        for kv in f.get(2).copied().unwrap_or("").split(';').filter(|x| !x.is_empty()) {
            let (k, v) = kv.split_once('=').unwrap();
            match k {
                "type" => s.recall_edit_type(&mut e, v.parse().unwrap()).unwrap(),
                "asap" => e.asap = v == "Y",
                "dis" => {
                    e.disabled = v == "Y";
                    Session::recall_edit_disabled(&mut e);
                }
                "bal" => e.balance = v.into(),
                "disdate" => e.disable_date = v.into(),
                "due" => e.date_due = v.into(),
                "y" => e.years = v.into(),
                "m" => e.months = v.into(),
                "w" => e.weeks = v.into(),
                "d" => e.days = v.into(),
                "pat" => e.pattern = v.into(),
                "note" => e.note = v.into(),
                "status" => e.status_index = v.parse().unwrap(),
                x => panic!("{x}"),
            }
        }
        match s.recall_edit_save(&mut e) {
            Ok(()) => println!("SAVED OK"),
            Err(err) => println!("SAVED None {err}"),
        }
    }
}
