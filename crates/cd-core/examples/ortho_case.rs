//! The Ortho Case window's steps, printed as OrthoCaseRef prints 24.3's (scripts/oracle/OrthoCaseRef.cs; see there for
//! the modes and steps). The session is made directly (no log-on entry is written).
use cd_core::ortho_case::{OrthoBox, OrthoCaseEdit};
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;

fn bx(k: &str) -> Option<OrthoBox> {
    use OrthoBox::*;
    Some(match k {
        "total" => TotalFee,
        "pri" => Primary,
        "sec" => Secondary,
        "pat" => PatientFee,
        "bp" => BandingPercent,
        "ba" => BandingAmount,
        "dp" => DebondPercent,
        "da" => DebondAmount,
        "avp" => AllVisitsPercent,
        "ava" => AllVisitsAmount,
        "vc" => VisitCount,
        "vp" => VisitPercent,
        "va" => VisitAmount,
        _ => return None,
    })
}

fn show(e: &mut OrthoCaseEdit) {
    let mut line = "F".to_string();
    for k in ["total", "pri", "sec", "pat", "bp", "ba", "dp", "da", "avp", "ava", "vc", "vp", "va", "bd", "dd"] {
        let (text, on) = match k {
            "bd" => (e.banding_date.clone(), e.banding_date_on),
            "dd" => (e.debond_date.clone(), e.debond_date_on),
            "bp" | "ba" => (e.text(bx(k).unwrap()), e.banding_on),
            _ => (e.text(bx(k).unwrap()), e.fields_on),
        };
        line += &format!("|{k}={text}{}", if on { "" } else { "(off)" });
    }
    println!("{line}");
    let mut c: Vec<String> = e.completed.iter().cloned().collect();
    c.extend(e.remaining.iter().cloned());
    c.push(e.visits_complete.clone());
    c.push(e.length.clone());
    println!("C|{}", c.join("|"));
    println!(
        "L|{}|{}|{}|transfer={}{}|band={}{}|del={}|det={}|close={}",
        e.banding_date_label,
        e.debond_date_label,
        e.length_label,
        if e.is_transfer { "1" } else { "0" },
        if e.transfer_on { "" } else { "(off)" },
        e.banding_text,
        if e.transfer_on { "" } else { "(off)" },
        if e.can_delete { "1" } else { "0" },
        if e.can_detach { "1" } else { "0" },
        if e.can_close { "1" } else { "0" }
    );
    for r in e.schedule_rows() {
        println!("G|{}|{}", r.cells.join("\t"), if r.done { "done" } else { "" });
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pat: i64 = a[1].parse().unwrap();
    match a[0].as_str() {
        "rows" => {
            let (rows, add) = s.ortho_case_rows(pat, a[2] == "1").unwrap();
            for r in rows {
                println!("R|{}", r.cells.join("\t"));
            }
            println!("ADD|{}", if add { "1" } else { "0" });
            return;
        }
        "activate" => {
            if let Some(m) = s.ortho_case_activate(a[2].parse().unwrap(), pat).unwrap() {
                println!("MSG|{m}");
            }
            return;
        }
        _ => {}
    }
    let (mut e, first) = if a[0] == "new" { (s.ortho_case_open(pat, None).unwrap(), 2) } else { (s.ortho_case_open(pat, Some(a[2].parse().unwrap())).unwrap(), 3) };
    for step in &a[first..] {
        let p: Vec<&str> = step.split('~').collect();
        match p[0] {
            "set" => {
                let text = p.get(2).map_or(String::new(), |t| t.replace('_', " "));
                match p[1] {
                    "bd" => {
                        e.banding_date = text;
                        e.set_length();
                    }
                    "dd" => {
                        e.debond_date = text;
                        e.set_length();
                    }
                    k => e.changed(bx(k).unwrap(), &text),
                }
            }
            "leave" => e.left(bx(p[1]).unwrap()),
            "transfer" => e.set_transfer(p[1] == "1", false),
            "band" => {
                let proc = s.db.select_one::<Procedure>(p[1].parse::<i64>().unwrap()).unwrap().unwrap();
                if let Some(m) = s.ortho_banding_pick(&mut e, &proc).unwrap() {
                    println!("MSG|{m}");
                }
            }
            "detach" => {
                if s.ortho_case_detach(&mut e, p[1].parse().unwrap()).unwrap() {
                    s.ortho_case_delete(&e).unwrap();
                    println!("DELETED");
                    return;
                }
            }
            "show" => show(&mut e),
            "save" => match s.ortho_case_save(&mut e) {
                Ok(()) => println!("SAVED"),
                Err(err) => println!("MSG|{}", err.0),
            },
            "close" => match s.ortho_case_close(&mut e) {
                Ok(()) => println!("CLOSED"),
                Err(err) => println!("MSG|{}", err.0),
            },
            "delete" => {
                s.ortho_case_delete(&e).unwrap();
                println!("DELETED");
            }
            _ => {}
        }
    }
}
