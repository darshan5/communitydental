//! The Family module's toolbar on cdtest, step for step with scripts/oracle/FamilyRef.cs. Each argument is one step,
//! "name:arg:arg"; each prints one line:
//!   addstart:<cur>  addfinish:<new>:<cur>  delcheck:<pat>  del:<pat>  guarcheck:<pat>  guar:<pat>
//!   movestart:<pat>  moveguar:<pat>:<merged 0|1>:<target>  movenew:<pat>  moveexist:<pat>:<target>
//!   superself:<pat>  supercheck:<pat>:<picked>  superadd:<pat>:<picked>:<Y|N|->  superremove:<pat>
//!   disbandq:<pat>  disband:<pat>
use cd_core::family_tools::{DeleteStart, MoveStart, SuperAddStart};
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
        let line = match a[0] {
            "addstart" => match s.family_add_start(n(1)) {
                Ok(e) => format!("new {}", e.pat.pat_num),
                Err(e) => format!("error {}", e.0),
            },
            "addfinish" => s.family_add_finish(n(1), n(2)).map(|_| "ok".to_string()).unwrap_or_else(|e| format!("error {}", e.0)),
            "delcheck" => match s.family_delete_start(n(1)).unwrap() {
                DeleteStart::Refuse(m) => format!("refuse {}", m.replace('\r', "|")),
                DeleteStart::Ask => "ask".into(),
            },
            "del" => format!("next {}", s.family_delete(n(1)).unwrap().unwrap_or(0)),
            "guarcheck" => s.family_set_guarantor_check(n(1)).unwrap().map_or("ask".to_string(), |m| format!("refuse {m}")),
            "guar" => s.family_set_guarantor(n(1)).map(|_| "ok".to_string()).unwrap(),
            "movestart" => match s.family_move_start(n(1)).unwrap() {
                MoveStart::Refuse(m) => format!("refuse {m}"),
                MoveStart::Guarantor { with_merged } => format!("guarantor {}", with_merged as i32),
                MoveStart::Member => "member".into(),
            },
            "moveguar" => s.family_move_guarantor(n(1), a[2] == "1", n(3)).map(|_| "ok".to_string()).unwrap(),
            "movenew" => s.family_move_new_family(n(1)).map(|_| "ok".to_string()).unwrap(),
            "moveexist" => (if s.family_move_existing(n(1), n(2)).unwrap() { "True" } else { "False" }).to_string(),
            "superself" => format!("{}", s.family_super_add_self(n(1)).unwrap()),
            "supercheck" => match s.family_super_add_check(n(1), n(2)).unwrap() {
                SuperAddStart::Refuse(m) => format!("refuse {m}"),
                SuperAddStart::Ask => "ask".into(),
                SuperAddStart::Done => "done".into(),
            },
            "superadd" => {
                let ans = match a[3] {
                    "Y" => Some(true),
                    "N" => Some(false),
                    _ => None,
                };
                s.family_super_add(n(1), n(2), ans).map(|_| "ok".to_string()).unwrap()
            }
            "superremove" => s.family_super_remove(n(1)).unwrap().map_or("ok".to_string(), |m| format!("refuse {m}")),
            "disbandq" => s.family_super_disband_question(n(1)).unwrap().map_or("none".to_string(), |t| format!("ask {t}")),
            "disband" => s.family_super_disband(n(1)).map(|_| "ok".to_string()).unwrap(),
            "supergrid" => match s.family_super_grid(n(1)).unwrap() {
                None => "none".into(),
                Some((g, sel)) => format!(
                    "sel {} {}",
                    sel.map_or(-1, |i| i as i64),
                    g.rows.iter().map(|r| r.cells.iter().map(|c| format!("{}{}", if c.bold { "*" } else { "" }, c.text.replace("\r\n", "/"))).collect::<Vec<_>>().join("~")).collect::<Vec<_>>().join(" || ")
                ),
            },
            x => panic!("unknown step {x}"),
        };
        println!("{line}");
    }
}
