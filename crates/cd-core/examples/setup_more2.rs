//! Setup > Alert Categories, Code Groups, Scheduled Processes, Badges, Add User, Data Paths and File > Printers, step for
//! step as the reference program SetupRef2 (same arguments, same output). No log-on entry is written.
//!   alertcopy <num> | alertsave <num> <desc> <types csv|-> | alertdel <num> | alerttypes <num>
//!   codes <ops...> (add:name:codes:fixed:freq:age, edit:row:name:codes:fixed:freq:age, up:row, down:row, hidden:Y/N)
//!   schedsave <num|0> <action|-> <freq|-> <time|-> | scheddel <num> | schedprefs <YNYNY> | schedgrid
//!   printput <sit> <name|-> <Y/N> <Y/N> <ext|-> | printsimple <Y/N> | printgrid
//!   badge <user> <badge|-> | adduser | paths <storage> <doc|-> <export|-> <letter|-> <local|->
use cd_core::setup_more2::{AddUserStart, PRINT_SITS};
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::{AlertCategory, EnumCodeGroupFixed, ScheduledProcess, Userod};

fn dash(s: &str) -> String {
    if s == "-" { String::new() } else { s.to_string() }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups: Vec<i64> = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let msg = |r: cd_core::Result<()>| match r {
        Ok(()) => println!("OK"),
        Err(e) => println!("MSG {}", e.0.replace("\r\n", "~").replace('\n', "~")),
    };
    match a[0].as_str() {
        "alertcopy" => {
            let c = s.db.select_one::<AlertCategory>(a[1].parse::<i64>().unwrap()).unwrap().unwrap();
            println!("NEW {}", if s.alert_category_copy(&c).is_ok() { "True" } else { "False" });
        }
        "alerttypes" => {
            let c = s.db.select_one::<AlertCategory>(a[1].parse::<i64>().unwrap()).unwrap().unwrap();
            let e = s.alert_category_edit_open(&c).unwrap();
            for ((t, d), p) in e.types.iter().zip(&e.picked) {
                println!("{t}|{d}|{}", if *p { "X" } else { "" });
            }
        }
        "alertsave" => {
            let c = s.db.select_one::<AlertCategory>(a[1].parse::<i64>().unwrap()).unwrap().unwrap();
            let mut e = s.alert_category_edit_open(&c).unwrap();
            e.description = a[2].clone();
            let picked: Vec<i64> = dash(&a[3]).split(',').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
            e.picked = e.types.iter().map(|(t, _)| picked.contains(t)).collect();
            msg(s.alert_category_save(&e));
        }
        "alertdel" => msg(s.alert_category_delete(a[1].parse().unwrap())),
        "codes" => {
            let mut v = s.code_groups_open().unwrap();
            let mut row: Option<usize> = None;
            for op in &a[1..] {
                let f: Vec<&str> = op.split(':').collect();
                match f[0] {
                    "hidden" => {
                        v.show_hidden = f[1] == "Y";
                        v.fill();
                    }
                    "up" | "down" => {
                        let r = f[1].parse::<usize>().unwrap();
                        match v.move_row(r, f[0] == "up") {
                            Ok(n) => row = Some(n),
                            Err(m) => println!("MSG {m}"),
                        }
                    }
                    "add" | "edit" => {
                        let (idx, rest) = if f[0] == "add" { (None, &f[1..]) } else { (v.shown.get(f[1].parse::<usize>().unwrap()).copied(), &f[2..]) };
                        let mut e = s.code_group_edit_open(&v, idx);
                        e.name = rest[0].to_string();
                        e.codes = rest[1].replace(';', ",");
                        e.fixed = EnumCodeGroupFixed(rest[2].parse().unwrap());
                        e.show_freq = rest[3] == "Y";
                        e.show_age = rest[4] == "Y";
                        if let Err(x) = s.code_group_edit_save(&mut v, &e) {
                            println!("MSG {}", x.0);
                        }
                    }
                    _ => panic!("op"),
                }
            }
            let _ = row;
            for i in &v.shown {
                println!("{}", v.cells(*i).join("|"));
            }
            msg(s.code_groups_save(&v));
        }
        "schedsave" => {
            let num: i64 = a[1].parse().unwrap();
            let p = if num == 0 { None } else { s.db.select_one::<ScheduledProcess>(num).unwrap() };
            let mut e = s.sched_proc_edit_open(p.as_ref());
            if a[2] != "-" {
                e.action = Some(a[2].parse().unwrap());
            }
            if a[3] != "-" {
                e.freq = Some(a[3].parse().unwrap());
            }
            if a[4] != "-" {
                e.time = a[4].clone();
            }
            msg(s.sched_proc_save(&mut e));
        }
        "scheddel" => {
            let p = s.db.select_one::<ScheduledProcess>(a[1].parse::<i64>().unwrap()).unwrap();
            let e = s.sched_proc_edit_open(p.as_ref());
            msg(s.sched_proc_delete(&e));
        }
        "schedprefs" => {
            let mut v = s.sched_procs_open().unwrap();
            for (i, c) in a[1].chars().enumerate() {
                v.prefs[i] = c == 'Y';
            }
            msg(s.sched_procs_closed(&v));
        }
        "schedgrid" => {
            let v = s.sched_procs_open().unwrap();
            for i in 0..v.list.len() {
                println!("{}", v.cells(i).join("|"));
            }
        }
        "printput" => {
            let comp = std::env::var("COMPUTERNAME").unwrap_or_default();
            msg(s.printer_put_for_sit(a[1].parse().unwrap(), &comp, &dash(&a[2]), a[3] == "Y", a[4] == "Y", &dash(&a[5])));
        }
        "printsimple" => {
            let mut v = s.printers_open().unwrap();
            v.simple = a[1] == "Y";
            s.printers_fill(&mut v).unwrap();
            msg(s.printers_save(&v));
        }
        "printgrid" => {
            let v = s.printers_open().unwrap();
            for i in 0..v.rows.len() {
                println!("{}", v.cells(i).join("|"));
            }
            let _ = PRINT_SITS;
        }
        "badge" => {
            let u = s.db.select::<Userod>("WHERE UserName = ?", (a[1].clone(),)).unwrap().remove(0);
            msg(s.badge_save(u.user_num, &dash(&a[2])));
        }
        "adduser" => match s.security_add_user_open() {
            Ok(AddUserStart::Edit(e)) => println!("EDIT groups={:?} reset={}", e.selected_groups, e.user.is_password_reset_required),
            Ok(AddUserStart::AskGlobal) => println!("ASKGLOBAL"),
            Ok(AddUserStart::Notice(m)) => println!("MSG {m}"),
            Err(e) => println!("MSG {}", e.0),
        },
        "paths" => {
            let mut v = s.data_paths_open().unwrap();
            v.storage = a[1].parse().unwrap();
            v.doc_path = dash(&a[2]);
            v.export_path = dash(&a[3]);
            v.letter_path = dash(&a[4]);
            v.local_path = dash(&a[5]);
            msg(s.data_paths_save(&v));
        }
        _ => panic!("mode"),
    }
}
