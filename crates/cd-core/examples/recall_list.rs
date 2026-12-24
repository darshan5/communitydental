//! The recall list on cdtest, as RecallRef.exe: grid|from|to|group|prov|site|sort|show|reminded|conflict|types,
//! status|recallnums|defNum, comm|patnums, edit|recallnum|fields, recent|from|to, undocount|date, undo|date.
use cd_core::{auth, open};
use cd_db::Settings;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut s = auth::log_on(open(&settings).unwrap(), "admin", "").map_err(|e| e.1).unwrap();
    let mut v = s.recall_list_open().unwrap();
    let nums = |t: &str| t.split(',').filter(|x| !x.is_empty()).map(|x| x.parse::<i64>().unwrap()).collect::<Vec<_>>();
    for a in std::env::args().skip(2) {
        let f: Vec<&str> = a.split('|').collect();
        match f[0] {
            "grid" => {
                let fl = &mut v.filter;
                fl.date_from = f[1].into();
                fl.date_to = f[2].into();
                fl.group_families = f[3] == "Y";
                fl.prov_num = f[4].parse().unwrap();
                fl.site_num = f[5].parse().unwrap();
                fl.sort = f[6].parse().unwrap();
                fl.show_reminders = f[7].parse().unwrap();
                fl.include_reminded = f[8] == "Y";
                fl.show_conflicting = f[9] == "Y";
                fl.recall_types = nums(f[10]);
                if let Err(e) = s.recall_list_fill(&mut v) {
                    println!("MSG {e}");
                    continue;
                }
                println!("GRID");
                for r in &v.rows {
                    println!("{} {} g{} s{} | {}", r.recall_num, r.pat_num, r.guarantor, r.status, r.cells.join(" | ").replace("\r\n", "~"));
                }
            }
            "status" => {
                let def: i64 = f[2].parse().unwrap();
                v.set_status = v.statuses.iter().position(|d| d.def_num == def).map_or(0, |i| i + 1);
                let mut d = s.recall_list_set_status(&mut v, &nums(f[1])).unwrap();
                println!("NOTE {}", d.commlog.note);
                s.recall_list_commlog_save(&mut v, &mut d).unwrap();
            }
            "comm" => {
                let mut d = s.recall_list_commlog(&v, &nums(f[1]), false).unwrap();
                s.recall_list_commlog_save(&mut v, &mut d).unwrap();
            }
            "edit" => {
                let n: i64 = f[1].parse().unwrap();
                let old = s.db.select_one::<cd_model::Recall>(n).unwrap().unwrap();
                let mut e = s.recall_edit_open(old.pat_num, Some(n)).unwrap();
                for kv in f.get(2).copied().unwrap_or("").split(';').filter(|x| !x.is_empty()) {
                    let (k, val) = kv.split_once('=').unwrap();
                    match k {
                        "dis" => {
                            e.disabled = val == "Y";
                            cd_core::Session::recall_edit_disabled(&mut e);
                        }
                        "bal" => e.balance = val.into(),
                        "disdate" => e.disable_date = val.into(),
                        "note" => e.note = val.into(),
                        "status" => e.status_index = val.parse().unwrap(),
                        x => panic!("{x}"),
                    }
                }
                match s.recall_edit_save(&mut e) {
                    Ok(()) => println!("SAVED OK"),
                    Err(err) => {
                        println!("SAVED None {err}");
                        continue;
                    }
                }
                if let Some(mut d) = s.recall_list_after_edit(&old, &e.recall).unwrap() {
                    println!("NOTE {}", d.commlog.note);
                    s.recall_list_commlog_save(&mut v, &mut d).unwrap();
                }
            }
            "recent" => {
                v.remind_from = f[1].into();
                v.remind_to = f[2].into();
                s.recall_list_recent(&mut v).unwrap();
                println!("RECENT");
                for r in &v.recent {
                    println!("{} | {}", r.pat_num, r.cells.join(" | "));
                }
            }
            "undocount" => println!("COUNT {}", s.recall_undo_count(cd_core::format::parse_short_date(f[1]).unwrap()).unwrap()),
            "undo" => s.recall_undo(cd_core::format::parse_short_date(f[1]).unwrap()).unwrap(),
            x => panic!("{x}"),
        }
    }
}
