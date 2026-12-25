//! The patient referral windows through the port, with the reference program's modes and output (RefRef.exe,
//! cdtest only): list, add, move, attedit, change, detach, select, refedit, refdel, comm, slip.
use cd_core::referrals::*;
use cd_core::{auth, open};
use cd_db::Settings;
use cd_model::*;
use std::collections::BTreeMap;

fn esc(s: &str) -> String {
    s.replace('\r', "\\r").replace('\n', "\\n")
}

fn keys(args: &[String]) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for a in args {
        match a.split_once('=') {
            Some((k, v)) => m.insert(k.to_string(), v.to_string()),
            None => m.insert(a.clone(), String::new()),
        };
    }
    m
}

fn print_grid(w: &ReferralsWindow) {
    for r in &w.grid.rows {
        let c: Vec<String> = r.cells.iter().map(|c| esc(&c.text)).collect();
        println!("ROW|{}|{}", r.key, c.join("|"));
    }
    if let Some(m) = &w.warning {
        println!("MSG|{m}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let a = |i: usize| -> i64 { args[i].parse().unwrap() };
    match args[0].as_str() {
        "list" => print_grid(&s.referrals_open(a(1)).unwrap()),
        "add" => {
            let mut w = s.referrals_open(a(2)).unwrap();
            let r = s.db.select_one::<Referral>(a(3)).unwrap().unwrap();
            let kind = match args[1].as_str() {
                "from" => ReferralType::RefFrom,
                "to" => ReferralType::RefTo,
                _ => ReferralType::RefCustom,
            };
            match s.referral_attach(&mut w, &r, kind) {
                Ok(_) => print_grid(&w),
                Err(e) => println!("MSG|{}", e.0),
            }
        }
        "move" => {
            let mut w = s.referrals_open(a(1)).unwrap();
            s.referral_move(&mut w, args[2].parse().unwrap(), args[3] == "up").unwrap();
            print_grid(&s.referrals_open(a(1)).unwrap());
        }
        "attedit" | "change" => {
            let mut e = s.ref_attach_open(a(1)).unwrap().unwrap();
            println!(
                "LOAD|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                e.name,
                esc(&e.referral_note),
                e.ref_type,
                e.date,
                e.order,
                e.status,
                esc(&e.note),
                if e.transition { "True" } else { "False" },
                e.date_complete,
                e.prov.map(|p| p.to_string()).unwrap_or("none".into())
            );
            for (_, d) in &e.slips {
                println!("SLIP|{d}");
            }
            if args[0] == "change" {
                s.ref_attach_change(&mut e, a(2)).unwrap();
            }
            for (k, v) in keys(&args[2..]) {
                match k.as_str() {
                    "type" => e.ref_type = v.parse().unwrap(),
                    "prov" => e.prov = if v == "none" { None } else { Some(v.parse().unwrap()) },
                    "date" => e.date = v,
                    "status" => e.status = v.parse().unwrap(),
                    "note" => e.note = v,
                    "toc" => e.transition = v == "1",
                    "done" => e.date_complete = v,
                    _ => {}
                }
            }
            match s.ref_attach_save(&mut e) {
                Ok(()) => println!("SAVED"),
                Err(x) => println!("MSG|{}", x.0),
            }
        }
        "detach" => {
            let e = s.ref_attach_open(a(1)).unwrap().unwrap();
            s.ref_attach_detach(&e).unwrap();
            print_grid(&s.referrals_open(e.cur.pat_num).unwrap());
        }
        "select" => {
            let mut w = s.referral_select_open().unwrap();
            for (k, v) in keys(&args[1..]) {
                let b = v == "1";
                match k.as_str() {
                    "hidden" => w.filter.hidden = b,
                    "pat" => w.filter.patients = b,
                    "doc" => w.filter.doctors = b,
                    "other" => w.filter.other = b,
                    "pref" => w.filter.preferred = b,
                    "search" => w.filter.search = v,
                    _ => {}
                }
            }
            s.referral_select_fill(&mut w).unwrap();
            for r in &w.grid.rows {
                let c: Vec<String> = r.cells.iter().map(|c| esc(&c.text)).collect();
                println!("SEL|{}|{}|{}", r.key, c.join("|"), if r.text_color.is_some() { "gray" } else { "" });
            }
            println!("COUNT|{}", w.count_text);
        }
        "refedit" => {
            let mut e = if args[1] == "new" {
                s.referral_new(None).unwrap()
            } else if let Some(p) = args[1].strip_prefix("newpat:") {
                s.referral_new(Some(p.parse().unwrap())).unwrap()
            } else {
                s.referral_edit_open(a(1)).unwrap().unwrap()
            };
            let r = &e.cur;
            println!(
                "LOAD|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}{}{}|{}|{}|{}|to={}|from={}",
                if e.is_new { "True" } else { "False" },
                if e.is_patient { "True" } else { "False" },
                r.l_name,
                r.f_name,
                r.m_name,
                r.address,
                r.city,
                r.e_mail,
                r.ssn,
                e.phone1,
                e.phone2,
                e.phone3,
                r.phone2,
                e.specialty.map(|x| x as i64).unwrap_or(-1),
                e.slip,
                e.pats_to.join(","),
                e.pats_from.join(",")
            );
            let k = keys(&args[2..]);
            for (key, v) in &k {
                let v = v.clone();
                let c = &mut e.cur;
                match key.as_str() {
                    "lname" => c.l_name = v,
                    "fname" => c.f_name = v,
                    "mname" => c.m_name = v,
                    "title" => c.title = v,
                    "addr" => c.address = v,
                    "addr2" => c.address2 = v,
                    "city" => c.city = v,
                    "st" => c.st = v,
                    "zip" => c.zip = v,
                    "p1" => e.phone1 = v,
                    "p2" => e.phone2 = v,
                    "p3" => e.phone3 = v,
                    "phone2" => c.phone2 = v,
                    "ssn" => c.ssn = v,
                    "npi" => c.national_prov_id = v,
                    "email" => c.e_mail = v,
                    "biz" => c.business_name = v,
                    "note" => c.note = v,
                    "dnote" => c.display_note = v,
                    "hidden" => c.is_hidden = v == "1",
                    "notperson" => c.not_person = v == "1",
                    "doctor" => c.is_doctor = v == "1",
                    "pref" => c.is_preferred = v == "1",
                    "spec" => e.specialty = Some(v.parse().unwrap()),
                    "slip" => e.slip = v.parse().unwrap(),
                    _ => {}
                }
            }
            match s.referral_save(&mut e, k.contains_key("anyway")) {
                Ok(Some(q)) => println!("ASK|{q}"),
                Ok(None) => println!("SAVED|{}", e.cur.l_name),
                Err(x) => println!("MSG|{}", x.0),
            }
        }
        "refdel" => {
            let e = s.referral_edit_open(a(1)).unwrap().unwrap();
            match s.referral_delete(&e) {
                Ok(()) => println!("DELETED"),
                Err(x) => println!("MSG|{}", x.0),
            }
        }
        "comm" => {
            let e = s.referral_edit_open(a(1)).unwrap().unwrap();
            let mut c = s.referral_comm_new(&e).unwrap();
            let k = keys(&args[2..]);
            c.cur.note = k.get("note").cloned().unwrap_or_default();
            c.anchored = k.contains_key("anchored");
            c.hidden = k.contains_key("hidden");
            c.cur.mode = CommItemMode(k.get("mode").map(|v| v.parse().unwrap()).unwrap_or(0));
            c.cur.sent_or_received = CommSentOrReceived(k.get("sent").map(|v| v.parse().unwrap()).unwrap_or(0));
            println!("{}", if s.referral_comm_save(&mut c).unwrap() { "SAVED" } else { "NOTSAVED" });
        }
        "slip" => {
            let at = s.db.select_one::<RefAttach>(a(1)).unwrap().unwrap();
            let r = s.db.select_one::<Referral>(at.referral_num).unwrap().unwrap();
            let f = s.sheet_create_referral_slip(at.pat_num, &r, at.prov_num).unwrap();
            println!("SHEET|{}|{}|{}|{}", f.sheet.sheet_type.name(), f.sheet.description, f.sheet.width, f.sheet.height);
            for x in &f.fields {
                println!("F|{}|{}|{}|{}|{}|{}|{}", x.field_type.name(), x.field_name, esc(&x.field_value), x.x_pos, x.y_pos, x.width, x.height);
            }
        }
        "imp" => {
            use cd_core::sheets_fill::import::*;
            let dump = |w: &ImportWindow| {
                for (i, r) in w.rows.iter().enumerate() {
                    if r.is_header {
                        println!("R|{i}|H|{}", r.field_name);
                        continue;
                    }
                    println!(
                        "R|{i}||{}|{}|{}|{}|{}|{}|{}|{}",
                        esc(r.label()),
                        esc(&r.old_display),
                        esc(&r.new_display),
                        esc(&r.imp_display),
                        if r.do_import { "X" } else { "" },
                        if r.new_red { "red" } else { "" },
                        if r.imp_red { "red" } else { "" },
                        if r.imp == Imp::None { "null" } else { "" }
                    );
                }
            };
            let mut w = match s.sheet_import_open(a(1)) {
                Ok(w) => w,
                Err(e) => {
                    println!("MSG|{}", e.0);
                    return;
                }
            };
            for m in &w.messages {
                println!("MSG|{m}");
            }
            dump(&w);
            for step in &args[2..] {
                let p: Vec<&str> = step.split('|').collect();
                if p[0] == "import" {
                    match s.sheet_import_run(&mut w) {
                        Ok(msgs) => {
                            for m in msgs {
                                println!("MSG|{m}");
                            }
                        }
                        Err(e) => println!("MSG|{}", e.0),
                    }
                    continue;
                }
                let i: usize = p[1].parse().unwrap();
                if w.rows[i].is_header {
                    continue;
                }
                let v = p.get(2).copied().unwrap_or("");
                let msg = match p[0] {
                    "toggle" => w.toggle(i),
                    "text" => w.not_editable(i).or_else(|| w.set_text(i, v)),
                    "enum" => w.not_editable(i).or_else(|| {
                        let n: i64 = v.parse().unwrap();
                        w.set_enum(i, if n < 0 { None } else { Some(n) });
                        None
                    }),
                    "yn" => w.not_editable(i).or_else(|| {
                        w.set_yn(i, v.parse().unwrap());
                        None
                    }),
                    "date" => w.set_date(i, v),
                    _ => None,
                };
                if let Some(m) = msg {
                    println!("MSG|{m}");
                }
                println!("STEP|{step}");
                dump(&w);
            }
        }
        m => eprintln!("unknown mode {m}"),
    }
}
