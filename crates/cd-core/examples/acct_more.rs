//! The Account module windows, printed as AcctMoreRef prints 24.3's (scripts/oracle/AcctMoreRef.cs).
//!   acct_more multi <patNum> <procNums,...|-> step...
//!     Steps: calc=A|I|E  amttype=F|R|P  amt=X  date=M/d/yyyy  note=text_with_underscores  pos=i  neg=i  prov=i
//!            sel=r,r,...|-  add  del  upd  save. The grid is printed after every step.
//! The session is made directly (no log-on entry is written).
use cd_core::account_entries::CreditCalc;
use cd_core::adj_multi::{AdjMulti, AmtType, MultiResult, RowTag};
use cd_core::{open, Session};
use cd_db::Settings;
use cd_model::*;

fn grid(w: &AdjMulti) {
    for r in &w.rows {
        let tag = match r.tag {
            RowTag::Header => "H",
            RowTag::Proc(_) => "P",
            RowTag::Adj(_) => "A",
        };
        println!("{tag}|{}", r.cells.iter().map(|c| c.replace('\r', "\\r").replace('\n', "\\n")).collect::<Vec<_>>().join("\t"));
    }
}

fn main() {
    let settings = Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() };
    let mut db = open(&settings).unwrap();
    let user = db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    let groups = db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (user.user_num,)).unwrap().into_iter().map(|r| r[0].as_i64()).collect();
    let mut s = Session { db, user, groups, today_override: None };
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a[0].as_str() {
        "multi" => {
            let pat: i64 = a[1].parse().unwrap();
            let procs: Vec<i64> = if a[2] == "-" { vec![] } else { a[2].split(',').map(|x| x.parse().unwrap()).collect() };
            let mut w = s.adj_multi_open(pat, &procs).unwrap();
            println!("S|open");
            grid(&w);
            for step in &a[3..] {
                let (k, v) = step.split_once('=').unwrap_or((step.as_str(), ""));
                match k {
                    "calc" => {
                        w.calc = match v {
                            "A" => CreditCalc::AllocatedOnly,
                            "I" => CreditCalc::IncludeAll,
                            _ => CreditCalc::ExcludeAll,
                        };
                        s.adj_multi_fill(&mut w).unwrap();
                    }
                    "amttype" => {
                        w.amt_type = match v {
                            "F" => AmtType::Fixed,
                            "R" => AmtType::PercentRemBal,
                            _ => AmtType::PercentFee,
                        }
                    }
                    "amt" => w.amount = v.into(),
                    "date" => w.date = v.into(),
                    "note" => w.note = v.replace('_', " "),
                    "pos" => {
                        w.sel_pos = Some(v.parse().unwrap());
                        w.sel_neg = None;
                    }
                    "neg" => {
                        w.sel_neg = Some(v.parse().unwrap());
                        w.sel_pos = None;
                    }
                    "prov" => w.prov_idx = Some(v.parse().unwrap()),
                    "sel" => w.selected = if v == "-" { vec![] } else { v.split(',').map(|x| x.parse().unwrap()).collect() },
                    "add" => match s.adj_multi_add(&mut w, None).unwrap() {
                        MultiResult::Done => println!("R|True"),
                        MultiResult::Ask(m) => println!("M|{m:?}"),
                        MultiResult::Stopped => println!("R|False"),
                    },
                    "del" => s.adj_multi_delete(&mut w).unwrap(),
                    "upd" => {
                        if let Some(m) = s.adj_multi_update(&mut w).unwrap() {
                            println!("M|{m}");
                        }
                    }
                    "save" => match s.adj_multi_save(&mut w, None, None).unwrap() {
                        MultiResult::Done => println!("R|OK"),
                        MultiResult::Ask(m) => println!("M|{m:?}"),
                        MultiResult::Stopped => println!("R|None"),
                    },
                    _ => panic!("unknown step {step}"),
                }
                println!("S|{step}");
                grid(&w);
            }
        }
        _ => panic!("unknown mode"),
    }
}
