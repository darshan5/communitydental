//! Manage > Billing's Send, printed as the reference program BillSendRef prints 24.3's (cdtest only).
//!   send <nums,comma> <Y|N history answer> [master.pdf]
use cd_core::billing_send::HISTORY_QUESTION;
use cd_core::Session;
use cd_db::{Db, Settings};
use cd_model::*;

fn main() {
    let db = Db::connect(&Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }).unwrap();
    let mut s = Session { db, user: Userod::default(), groups: vec![], today_override: None };
    s.user = s.db.select::<Userod>("WHERE UserName = 'Admin'", ()).unwrap().remove(0);
    s.groups = s.db.rows("SELECT UserGroupNum FROM usergroupattach WHERE UserNum = ?", (s.user.user_num,)).unwrap().iter().map(|r| r[0].as_i64()).collect();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let esc = |v: &str| v.replace('\r', "\\r").replace('\n', "\\n");
    assert_eq!(args[0], "send");
    let nums: Vec<i64> = args[1].split(',').map(|x| x.parse().unwrap()).collect();
    let yes = args[2] == "Y";
    let mut ok = true;
    let mut proceeded = false;
    if s.billing_send_history_question(&nums, false).unwrap() {
        println!("ASK {}", esc(HISTORY_QUESTION));
        if !yes {
            ok = false;
        }
        proceeded = yes;
    }
    let r = if ok { Some(s.billing_send(&nums, proceeded).unwrap()) } else { None };
    if let Some(r) = &r {
        if let Some(p) = &r.stopped {
            println!("PROMPT {}", esc(p));
            ok = false;
        } else if r.skipped.is_empty() {
            println!("PROMPT {}", esc(&r.message));
        } else {
            println!("ASK {}", esc(&r.message));
        }
    }
    println!("RESULT {}", if ok { "True" } else { "False" });
    let r = r.unwrap_or_default();
    println!("COUNTS printed={} emailed={} elect={} texted={} deleted={}", r.printed, r.emailed, r.sent_elect, r.texted, r.skipped_deleted);
    for k in &r.skipped {
        println!("SKIP {} {} {}", k.pat_num, k.reason.name(), esc(&k.error));
    }
    match &r.master {
        Some(m) => {
            println!("MASTER pages={}", m.pages.len());
            if let (Some(path), Some(pdf)) = (args.get(3), &r.master_pdf) {
                std::fs::write(path, pdf).unwrap();
            }
        }
        None => println!("MASTER none"),
    }
}
