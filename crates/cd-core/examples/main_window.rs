//! The main window's pieces on cdtest, step for step with scripts/oracle/MainWinRef.cs. Each argument is one step,
//! "name:arg:arg"; each prints one line:
//!   user:<name>  hist:<pat,pat,...>:<current>  popshow:<pat>  famgrid:<pat>:<deleted 0|1>
//!   popadd:<pat>:<level>:<text>[:<disabled>]  popedit:<popup>:<level>:<text>[:<disabled>]  popdel:<popup>
//!   popdisp:<popup>:<text>  audit:<popup>  alerts:<clinic>  markread:<clinic>:<row>  alertdel:<n,n>
use cd_core::main_window::{PatHistory, PatMenuItem, PopupEvents};
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    for step in std::env::args().skip(1) {
        let a: Vec<&str> = step.split(':').collect();
        let n = |i: usize| -> i64 { a[i].parse().unwrap() };
        let rest = |i: usize| -> String { if a.len() > i { a[i..].join(":") } else { String::new() } };
        let line = match a[0] {
            "user" => {
                s.user = s.db.select::<Userod>("WHERE UserName = ?", (a[1],)).unwrap().remove(0);
                s.groups = s.db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (s.user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
                format!("user {}", s.user.user_num)
            }
            "hist" => {
                let mut h = PatHistory::default();
                let mut changed = vec![];
                for p in a[1].split(',') {
                    let pat = s.db.select_one::<Patient>(p.parse::<i64>().unwrap()).unwrap().unwrap();
                    changed.push(if h.add(&pat) { "1" } else { "0" });
                }
                let cur = n(2);
                let fam = s.main_family(cur).unwrap();
                let items: Vec<String> = h
                    .menu(cur, &fam)
                    .into_iter()
                    .map(|m| match m {
                        PatMenuItem::Pat(_, t) => t,
                        PatMenuItem::Separator => "-".into(),
                        PatMenuItem::Family => "FAMILY".into(),
                    })
                    .collect();
                format!("{} {}", changed.join(","), items.join("|"))
            }
            "popshow" => {
                let p = s.db.select_one::<Patient>(n(1)).unwrap().unwrap();
                s.popups_for_patient(&p).unwrap().iter().map(|x| format!("{}={}", x.popup_num, x.description)).collect::<Vec<_>>().join("|")
            }
            "famgrid" => {
                let p = s.db.select_one::<Patient>(n(1)).unwrap().unwrap();
                let rows = s.popups_family_rows(&p, a[2] == "1", &PopupEvents::default()).unwrap();
                rows.iter()
                    .map(|r| {
                        let mut c = vec![r.patient.clone(), r.level.clone(), r.disabled.clone(), r.last_viewed.clone()];
                        if a[2] == "1" {
                            c.push(r.deleted.clone());
                        }
                        c.push(r.message.clone());
                        format!("{}#{}", c.join("~"), r.popup.popup_num)
                    })
                    .collect::<Vec<_>>()
                    .join("|")
            }
            "popadd" => {
                let popup = Popup { pat_num: n(1), popup_level: EnumPopupLevel::Patient, ..Default::default() };
                let mut e = s.popup_edit_open(popup, true, None).unwrap();
                e.level = n(2) as usize;
                e.description = a[3].to_string();
                e.disabled_text = rest(4);
                match s.popup_edit_save(&e) {
                    Ok(()) => {
                        let num = s.db.rows("SELECT MAX(PopupNum) FROM popup WHERE PatNum = ?", (n(1),)).unwrap()[0][0].as_i64();
                        format!("inserted {num}")
                    }
                    Err(x) => x.0,
                }
            }
            "popedit" => match s.db.select_one::<Popup>(n(1)).unwrap().filter(|p| !p.is_archived) {
                None => "gone".into(),
                Some(p) => {
                    let mut e = s.popup_edit_open(p, false, None).unwrap();
                    e.level = n(2) as usize;
                    e.description = a[3].to_string();
                    e.disabled_text = rest(4);
                    match s.popup_edit_save(&e) {
                        Ok(()) => "updated".into(),
                        Err(x) => x.0,
                    }
                }
            },
            "popdel" => {
                let p = s.db.select_one::<Popup>(n(1)).unwrap().unwrap();
                let e = s.popup_edit_open(p, false, None).unwrap();
                s.popup_edit_delete(&e).unwrap();
                "ok".into()
            }
            "popdisp" => {
                let p = s.db.select_one::<Popup>(n(1)).unwrap().unwrap();
                let pat = s.db.select_one::<Patient>(p.pat_num).unwrap().unwrap();
                match s.popups_for_patient(&pat).unwrap().into_iter().find(|x| x.popup_num == n(1)) {
                    None => "not shown".into(),
                    Some(x) => {
                        let show = s.popup_display(x).unwrap();
                        format!("minutes {}", s.popup_display_save(&show, a[2], true).unwrap())
                    }
                }
            }
            "audit" => {
                let p = s.db.select_one::<Popup>(n(1)).unwrap().unwrap();
                s.popup_audit_rows(&p)
                    .unwrap()
                    .iter()
                    .map(|r| {
                        let c0 = if r.cells[0].is_empty() { "" } else { "entry" };
                        let c1 = if r.cells[1].is_empty() { "" } else { "prev" };
                        format!("{c0}~{c1}~{}~{}~{}", r.cells[2], r.cells[3], r.cells[4])
                    })
                    .collect::<Vec<_>>()
                    .join("|")
            }
            "alerts" => {
                let al = s.alerts_for_user(n(1)).unwrap();
                let (menu, red) = al.menu_text();
                let rows: Vec<String> = al.grid().iter().zip(&al.items).map(|(g, a)| format!("{}#{}[{}]", g.join("~"), a.item.alert_item_num, a.nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))).collect();
                format!("{menu}{} {}", if red { " red" } else { "" }, rows.join("|"))
            }
            "markread" => {
                let al = s.alerts_for_user(n(1)).unwrap();
                let nums: Vec<i64> = al.items[n(2) as usize].nums.iter().copied().filter(|x| !al.is_read(*x)).collect();
                s.alerts_mark_read(&al, &nums).unwrap();
                let mut nums = nums;
                nums.sort();
                format!("read {}", nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
            }
            "markreadnum" => {
                let al = s.alerts_for_user(n(1)).unwrap();
                let i = al.items.iter().position(|x| x.nums.contains(&n(2))).unwrap();
                let nums: Vec<i64> = al.items[i].nums.iter().copied().filter(|x| !al.is_read(*x)).collect();
                s.alerts_mark_read(&al, &nums).unwrap();
                let mut nums = nums;
                nums.sort();
                format!("read {}", nums.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
            }
            "alertdel" => {
                let nums: Vec<i64> = a[1].split(',').map(|x| x.parse().unwrap()).collect();
                s.alerts_delete(&nums).unwrap();
                "ok".into()
            }
            x => format!("unknown step {x}"),
        };
        println!("{line}");
    }
}
