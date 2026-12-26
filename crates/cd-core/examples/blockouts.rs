//! Blockouts, in the same modes as the reference program BlockoutRef (cdtest only). Prints MSG|... for a refusal or
//! question, then "done".
use cd_core::blockouts::{Blockout, BlockoutSave};
use cd_core::schedule_setup::short_tod;
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;
use chrono::NaiveDateTime;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (s.user.user_num,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let at = |t: &str| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").unwrap();
    let get = |s: &mut Session, num: &str| -> Blockout {
        let n: i64 = num.parse().unwrap();
        let sched = s.db.select_one::<Schedule>(n).unwrap().unwrap();
        let ops = s.db.rows("SELECT OperatoryNum FROM scheduleop WHERE ScheduleNum = ?", (n,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
        Blockout { sched, ops }
    };
    let show = |r: cd_core::Result<BlockoutSave>| match r {
        Ok(BlockoutSave::Done) => {}
        Ok(BlockoutSave::Ask(_)) => println!("MSG|ask"),
        Err(e) => println!("MSG|{}", e.0),
    };
    let fill = |e: &mut cd_core::blockouts::BlockoutEdit, typ: &str, start: &str, stop: &str, ops: &str, note: &str| {
        e.type_index = e.types.iter().position(|d| d.def_num.to_string() == typ).unwrap();
        if start != "-" {
            e.start = start.into();
        }
        if stop != "-" {
            e.stop = stop.into();
        }
        let ops: Vec<i64> = ops.split(',').map(|x| x.parse().unwrap()).collect();
        e.op_selected = e.op_list.iter().map(|o| ops.contains(&o.operatory_num)).collect();
        e.note = note.into();
    };
    let replace = |x: Option<&String>| match x.map(|v| v.as_str()) {
        Some("Y") => Some(true),
        Some("N") => Some(false),
        _ => None,
    };
    match a[0].as_str() {
        "add" => {
            let mut e = s.blockout_new(at(&a[1]), a[2].parse().unwrap(), a[3].parse().unwrap()).unwrap();
            fill(&mut e, &a[4], &a[5], &a[6], &a[7], &a[8]);
            let r = s.blockout_save(&mut e, replace(a.get(9)));
            show(r);
        }
        "edit" => {
            let b = get(&mut s, &a[1]);
            let mut e = s.blockout_open(&b).unwrap();
            fill(&mut e, &a[2], &a[3], &a[4], &a[5], &a[6]);
            let r = s.blockout_save(&mut e, replace(a.get(7)));
            show(r);
        }
        "del" => {
            let b = get(&mut s, &a[1]);
            let e = s.blockout_open(&b).unwrap();
            s.blockout_delete_edit(&e).unwrap();
        }
        "mdel" => {
            let b = get(&mut s, &a[1]);
            s.blockout_delete(&b).unwrap();
        }
        "cut" => {
            let b = get(&mut s, &a[1]);
            s.blockout_cut(&b).unwrap();
        }
        "paste" => {
            let b = get(&mut s, &a[1]);
            let clip = s.blockout_copy(&b).unwrap();
            let r = s.blockout_paste(&clip, at(&a[2]), a[3].parse().unwrap(), a[4].parse().unwrap(), replace(a.get(5)));
            show(r);
        }
        "clearday" => s.blockout_clear_day(chrono::NaiveDate::parse_from_str(&a[1], "%Y-%m-%d").unwrap()).unwrap(),
        "clearop" => s.blockout_clear_op(a[1].parse().unwrap(), chrono::NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap()).unwrap(),
        "clearclinic" => s.blockout_clear_clinic(a[1].parse().unwrap(), chrono::NaiveDate::parse_from_str(&a[2], "%Y-%m-%d").unwrap()).unwrap(),
        "ccp" => {
            let d = |t: &str| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").unwrap();
            let clip = cd_core::blockouts::BlockoutClip { start: Some(d(&a[2])), end: Some(d(&a[3])), view_num: a[1].parse().unwrap() };
            let rep = if a[7] == "-" { None } else { Some(a[7].as_str()) };
            match s.blockout_ccp_paste(&clip, d(&a[4]), a[5] == "Y", a[6] == "Y", rep) {
                Ok(None) => {}
                Ok(Some(m)) => println!("MSG|{m}"),
                Err(e) => println!("MSG|{}", e.0),
            }
        }
        m => panic!("unknown mode {m}"),
    }
    let _ = short_tod;
    println!("done");
}
