//! The recall list on cdtest, as RecallRef.exe: grid|from|to|group|prov|site|sort|show|reminded|conflict|types,
//! addr|recallNums|Y or N|sort, mail|recallNum:patNum:numReminders,..., sched|recallNum|patNum|P or F, status|recallnums|defNum, comm|patnums, edit|recallnum|fields, recent|from|to, undocount|date, undo|date.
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
                // An optional 12th field: the clinic (-1 All).
                fl.clinic = f.get(11).and_then(|c| c.parse::<i64>().ok()).filter(|c| *c >= 0);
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
            "addr" => {
                let nums: Vec<i64> = f[1].split(',').map(|x| x.parse().unwrap()).collect();
                println!("ADDR");
                for r in s.recall_addr_table(&nums, f[2] == "Y", f[3].parse().unwrap()).unwrap() {
                    let c = [r.address, r.city, r.clinic_num.to_string(), r.date_due, r.fam_list, r.guar_l_name, r.num_reminders.to_string(), r.pat_name_f, r.pat_name_fl, r.pat_nums, r.recall_nums, r.state, r.zip, r.language];
                    println!("{}", c.iter().map(|x| x.replace("\r\n", "~")).collect::<Vec<_>>().join(" | "));
                }
            }
            "mail" => {
                let rows: Vec<cd_core::recall_list::RecallListRow> = f[1]
                    .split(',')
                    .map(|one| {
                        let x: Vec<&str> = one.split(':').collect();
                        cd_core::recall_list::RecallListRow { recall_num: x[0].parse().unwrap(), pat_num: x[1].parse().unwrap(), num_reminders: x[2].parse().unwrap(), ..Default::default() }
                    })
                    .collect();
                s.recall_process_comms(&rows).unwrap();
            }
            "sched" => {
                // sched|recallNum|patNum|P or F, as RecallRef.exe prints it.
                let mut one = cd_core::recall_list::RecallListView::default();
                one.rows = vec![cd_core::recall_list::RecallListRow { pat_num: f[2].parse().unwrap(), recall_num: f[1].parse().unwrap(), ..Default::default() }];
                match s.recall_sched(&one, &[0], f[3] == "F") {
                    Err(e) => println!("NOTICE {}", e.0.lines().next().unwrap_or("")),
                    Ok(r) => {
                        if let Some(n) = &r.notice {
                            for l in n.lines() {
                                println!("NOTICE {l}");
                            }
                        }
                        for a in &r.apt_nums {
                            let apt = s.db.select_one::<cd_model::Appointment>(*a).unwrap().unwrap();
                            println!("APT {}", apt.pat_num);
                        }
                        if let Some(d) = r.date {
                            println!("DATE {}", cd_core::format::short_date(d));
                        }
                    }
                }
            }
            x => panic!("{x}"),
        }
    }
}
